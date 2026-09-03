use crate::gemini::protocol::{
    ClientContent, ClientContentMessage, Content, GenerationConfig, InlineData, Part,
    RealtimeInput, RealtimeInputMessage, ServerMessage, Setup, SetupMessage,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{broadcast, mpsc};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

pub async fn run_gemini_session(
    api_key: String,
    model: String,
    mut audio_rx: broadcast::Receiver<Vec<i16>>,
    audio_tx: mpsc::UnboundedSender<Vec<i16>>,
) -> Result<()> {
    let url = format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1alpha.GenerativeService.BidiGenerateContent?key={}",
        api_key
    );

    let (ws_stream, _) = connect_async(url)
        .await
        .context("Failed to connect to Gemini WebSocket")?;
    println!("Gemini Live: Connected");

    let (mut write, mut read) = ws_stream.split();

    // 1. Send Setup Message
    let setup_msg = SetupMessage {
        setup: Setup {
            model,
            generation_config: GenerationConfig {
                response_modalities: vec!["AUDIO".to_string()],
            },
            system_instruction: Content {
                role: None,
                parts: vec![Part {
                    text: Some(
                        "Automatically detect the language of the incoming speech.\n\
                        Translate all spoken input into natural English.\n\
                        Do not answer the speaker.\n\
                        Do not summarize.\n\
                        Do not add information.\n\
                        Preserve the original meaning and intent.\n\
                        Return the English translation as natural spoken audio."
                            .to_string(),
                    ),
                    inline_data: None,
                }],
            },
        },
    };

    let setup_json = serde_json::to_string(&setup_msg)?;
    write.send(Message::Text(setup_json.into())).await?;

    let setup_notify = std::sync::Arc::new(tokio::sync::Notify::new());
    let setup_notify_clone = setup_notify.clone();

    // 2. Spawn audio sender task
    let sender_task = tokio::spawn(async move {
        // Wait until server confirms setup is complete
        setup_notify_clone.notified().await;

        let init_msg = ClientContentMessage {
            client_content: ClientContent {
                turns: vec![Content {
                    role: Some("user".to_string()),
                    parts: vec![Part {
                        text: Some("Hello! Voice session started. Please briefly introduce yourself in English and tell me you are listening.".to_string()),
                        inline_data: None,
                    }],
                }],
                turn_complete: true,
            },
        };
        if let Ok(init_json) = serde_json::to_string(&init_msg) {
            let _ = write.send(Message::Text(init_json.into())).await;
        }

        let mut buffer = Vec::new();
        while let Ok(chunk) = audio_rx.recv().await {
            buffer.extend(chunk);
            if buffer.len() >= 2048 {
                let mut bytes = Vec::with_capacity(buffer.len() * 2);
                for &sample in &buffer {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }

                let b64_data = BASE64.encode(&bytes);
                let msg = RealtimeInputMessage {
                    realtime_input: RealtimeInput {
                        audio: InlineData {
                            mime_type: "audio/pcm;rate=16000".to_string(),
                            data: b64_data,
                        },
                    },
                };

                if let Ok(json) = serde_json::to_string(&msg) {
                    if write.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
                buffer.clear();
            }
        }
    });

    // 3. Receive responses task
    while let Some(msg_result) = read.next().await {
        let text_payload = match msg_result {
            Ok(Message::Text(text)) => Some(text),
            Ok(Message::Binary(bin)) => String::from_utf8(bin).ok(),
            Ok(Message::Close(frame)) => {
                if let Some(f) = frame {
                    println!("\n[Gemini connection closed: {:?} - {}]", f.code, f.reason);
                } else {
                    println!("\n[Gemini connection closed]");
                }
                break;
            }
            Err(e) => {
                eprintln!("\n[ERROR] WebSocket read error: {}", e);
                break;
            }
            _ => None,
        };

        if let Some(text) = text_payload {
            // Check for errors
            if text.contains("\"error\"") {
                eprintln!("\n[ERROR] Server error: {}", text);
                continue;
            }

            // Handle setup completion
            if text.contains("\"setupComplete\"") {
                println!("Translator: READY");
                setup_notify.notify_one();
                continue;
            }

            // Parse server message
            match serde_json::from_str::<ServerMessage>(&text) {
                Ok(server_msg) => {
                    if let Some(content) = server_msg.server_content {
                        if let Some(model_turn) = content.model_turn {
                            // Process all parts in the model turn (Gemini 3.1 can send multiple parts)
                            for part in model_turn.parts {
                                // Handle text transcript
                                if let Some(transcript_text) = part.text {
                                    use std::io::{self, Write};
                                    print!("{}", transcript_text);
                                    let _ = io::stdout().flush();
                                }

                                // Handle audio data
                                if let Some(inline) = part.inline_data {
                                    if inline.mime_type.contains("audio/pcm") {
                                        match BASE64.decode(&inline.data) {
                                            Ok(decoded) => {
                                                // Convert bytes to i16 PCM samples
                                                let mut audio_chunk =
                                                    Vec::with_capacity(decoded.len() / 2);
                                                for chunks in decoded.chunks_exact(2) {
                                                    let sample =
                                                        i16::from_le_bytes([chunks[0], chunks[1]]);
                                                    audio_chunk.push(sample);
                                                }

                                                if !audio_chunk.is_empty() {
                                                    if audio_tx.send(audio_chunk).is_err() {
                                                        eprintln!("\n[ERROR] Failed to send audio to playback channel");
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                eprintln!(
                                                    "\n[ERROR] Failed to decode audio: {}",
                                                    e
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    // Not a critical error - some messages might not be ServerMessage format
                    if !text.contains("setupComplete") {
                        eprintln!("\n[DEBUG] Could not parse message: {}", e);
                    }
                }
            }
        }
    }

    sender_task.abort();
    Ok(())
}
