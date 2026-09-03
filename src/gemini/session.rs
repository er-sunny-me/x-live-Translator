use crate::gemini::protocol::{
    Content, GenerationConfig, InlineData, Part, RealtimeInput, RealtimeInputMessage,
    ServerMessage, Setup, SetupMessage,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, Notify};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

#[derive(Debug, Clone)]
pub enum SessionType {
    Incoming, // System audio → MY_LANGUAGE (Hindi)
    Outgoing, // Microphone → TARGET_LANGUAGE (English)
}

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub api_key: String,
    pub model: String,
    pub session_type: SessionType,
    pub source_language: String, // "auto" for auto-detect
    pub target_language: String, // e.g., "hi" or "en"
    pub system_instruction: String,
}

impl SessionConfig {

    fn get_language_name(&self, code: &str) -> String {
        match code {
            "hi" => "Hindi".to_string(),
            "en" => "English".to_string(),
            "es" => "Spanish".to_string(),
            "fr" => "French".to_string(),
            "de" => "German".to_string(),
            "ja" => "Japanese".to_string(),
            "zh" => "Chinese".to_string(),
            "ko" => "Korean".to_string(),
            "ar" => "Arabic".to_string(),
            "ru" => "Russian".to_string(),
            _ => code.to_string(),
        }
    }

    fn get_session_prefix(&self) -> &str {
        match self.session_type {
            SessionType::Incoming => "[IN ]",
            SessionType::Outgoing => "[OUT]",
        }
    }
}

pub async fn run_gemini_session(
    config: SessionConfig,
    mut audio_rx: broadcast::Receiver<Vec<i16>>,
    audio_tx: mpsc::UnboundedSender<Vec<i16>>,
) -> Result<()> {
    let url = format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1alpha.GenerativeService.BidiGenerateContent?key={}",
        config.api_key
    );

    let (ws_stream, _) = connect_async(url)
        .await
        .context("Failed to connect to Gemini WebSocket")?;

    let prefix = config.get_session_prefix();
    println!("{} Gemini Live: Connected", prefix);

    let (mut write, mut read) = ws_stream.split();

    // Send Setup Message
    let setup_msg = SetupMessage {
        setup: Setup {
            model: config.model.clone(),
            generation_config: GenerationConfig {
                response_modalities: vec!["AUDIO".to_string()],
            },
            system_instruction: Content {
                role: None,
                parts: vec![Part {
                    text: Some(config.system_instruction.clone()),
                    inline_data: None,
                }],
            },
        },
    };

    let setup_json = serde_json::to_string(&setup_msg)?;
    write.send(Message::Text(setup_json.into())).await?;

    let setup_notify = Arc::new(Notify::new());
    let setup_notify_clone = setup_notify.clone();

    // Spawn audio sender task
    let sender_task = tokio::spawn(async move {
        // Wait until server confirms setup is complete
        setup_notify_clone.notified().await;

        let mut buffer = Vec::new();
        let mut continuous_chunks = 0;
        let chunk_limit = 35; // approx 5-6 seconds of buffered audio
        let pause_timeout = std::time::Duration::from_millis(500);

        loop {
            match tokio::time::timeout(pause_timeout, audio_rx.recv()).await {
                Ok(Ok(chunk)) => {
                    buffer.extend(chunk);
                    
                    if buffer.len() >= 2048 {
                        continuous_chunks += 1;

                        let mut bytes = Vec::with_capacity(buffer.len() * 2);
                        for &sample in &buffer {
                            bytes.extend_from_slice(&sample.to_le_bytes());
                        }

                        let encoded = BASE64.encode(&bytes);
                        let msg = RealtimeInputMessage {
                            realtime_input: RealtimeInput {
                                audio: InlineData {
                                    mime_type: "audio/pcm;rate=16000".to_string(),
                                    data: encoded,
                                },
                            },
                        };

                        if let Ok(json) = serde_json::to_string(&msg) {
                            if write.send(Message::Text(json.into())).await.is_err() {
                                break;
                            }
                        }
                        buffer.clear();

                        // Force turn complete if limit reached
                        if continuous_chunks >= chunk_limit {
                            let turn_msg = crate::gemini::protocol::ClientContentMessage {
                                client_content: crate::gemini::protocol::ClientContent {
                                    turns: vec![],
                                    turn_complete: true,
                                },
                            };
                            let turn_json = serde_json::to_string(&turn_msg).unwrap();
                            let _ = write.send(Message::Text(turn_json.into())).await;
                            
                            continuous_chunks = 0;
                        }
                    }
                }
                Ok(Err(_)) => {
                    // Channel closed
                    break;
                }
                Err(_) => {
                    // Timeout (pause in speech)
                    continuous_chunks = 0;
                }
            }
        }
    });

    // Receive responses
    while let Some(msg_result) = read.next().await {
        let text_payload = match msg_result {
            Ok(Message::Text(text)) => Some(text),
            Ok(Message::Binary(bin)) => String::from_utf8(bin).ok(),
            Ok(Message::Close(frame)) => {
                if let Some(f) = frame {
                    println!(
                        "\n{} Connection closed: {:?} - {}",
                        prefix, f.code, f.reason
                    );
                } else {
                    println!("\n{} Connection closed", prefix);
                }
                break;
            }
            Err(e) => {
                eprintln!("\n{} WebSocket read error: {}", prefix, e);
                break;
            }
            _ => None,
        };

        if let Some(text) = text_payload {
            // Check for errors
            if text.contains("\"error\"") {
                eprintln!("\n{} Server error: {}", prefix, text);
                continue;
            }

            // Handle setup completion
            if text.contains("\"setupComplete\"") {
                println!("{} Translator: READY", prefix);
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
                                    println!("{} Transcript: {}", prefix, transcript_text.trim());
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
                                                        eprintln!(
                                                            "\n{} Failed to send audio to playback channel",
                                                            prefix
                                                        );
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                eprintln!(
                                                    "\n{} Failed to decode audio: {}",
                                                    prefix, e
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(_) => {
                    // Not a critical error - some messages might not be ServerMessage format
                }
            }
        }
    }

    sender_task.abort();
    Ok(())
}
