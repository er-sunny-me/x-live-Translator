use crate::gemini::protocol::{InlineData, Part, RealtimeInput, RealtimeInputMessage};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::sync::{broadcast, Notify};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

pub async fn run_transcript_only_session(
    api_key: String,
    model: String,
    mut audio_rx: broadcast::Receiver<Vec<i16>>,
) -> Result<()> {
    let url = format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1alpha.GenerativeService.BidiGenerateContent?key={}",
        api_key
    );

    let (ws_stream, _) = connect_async(url)
        .await
        .context("Failed to connect to Gemini WebSocket")?;

    println!("🔗 Gemini Live: Connected");
    println!("📝 Transcript Mode: Listening to your voice");
    println!();

    let (mut write, mut read) = ws_stream.split();

    // Configure with input/output transcription enabled
    let setup_json = serde_json::json!({
        "setup": {
            "model": model,
            "generationConfig": {
                "responseModalities": ["AUDIO"]
            },
            "systemInstruction": {
                "parts": [{
                    "text": "Automatically detect the language of the incoming speech. Translate all spoken input into natural English. Provide clear spoken translations. Preserve the original meaning and intent."
                }]
            },
            "inputAudioTranscription": {},
            "outputAudioTranscription": {}
        }
    });

    write
        .send(Message::Text(setup_json.to_string()))
        .await?;

    let setup_notify = Arc::new(Notify::new());
    let setup_notify_clone = setup_notify.clone();

    // Spawn audio sender task
    let sender_task = tokio::spawn(async move {
        setup_notify_clone.notified().await;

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

    println!("🎤 Listening... Speak into your microphone");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!();

    while let Some(msg_result) = read.next().await {
        let text_payload = match msg_result {
            Ok(Message::Text(text)) => Some(text),
            Ok(Message::Binary(bin)) => String::from_utf8(bin).ok(),
            Ok(Message::Close(frame)) => {
                if let Some(f) = frame {
                    println!("\n❌ Connection closed: {:?} - {}", f.code, f.reason);
                } else {
                    println!("\n❌ Connection closed");
                }
                break;
            }
            Err(e) => {
                eprintln!("\n❌ WebSocket error: {}", e);
                break;
            }
            _ => None,
        };

        if let Some(text) = text_payload {
            if text.contains("\"error\"") {
                eprintln!("\n❌ Server error: {}", text);
                continue;
            }

            if text.contains("\"setupComplete\"") {
                println!("✅ Translator Ready - Start speaking!\n");
                setup_notify.notify_one();
                continue;
            }

            // Parse for transcripts
            if let Ok(json_value) = serde_json::from_str::<serde_json::Value>(&text) {
                // Check for input transcription (your voice)
                if let Some(input_transcript) = json_value
                    .get("serverContent")
                    .and_then(|sc| sc.get("inputTranscription"))
                    .and_then(|it| it.get("text"))
                    .and_then(|t| t.as_str())
                {
                    let now = chrono::Local::now();
                    println!("[{}] 🎤 YOU: {}", now.format("%H:%M:%S"), input_transcript);
                }

                // Check for output transcription (translated)
                if let Some(output_transcript) = json_value
                    .get("serverContent")
                    .and_then(|sc| sc.get("outputTranscription"))
                    .and_then(|ot| ot.get("text"))
                    .and_then(|t| t.as_str())
                {
                    let now = chrono::Local::now();
                    println!(
                        "[{}] 🔊 TRANSLATION: {}\n",
                        now.format("%H:%M:%S"),
                        output_transcript
                    );
                }

                // Check for text parts in model turn
                if let Some(parts) = json_value
                    .get("serverContent")
                    .and_then(|sc| sc.get("modelTurn"))
                    .and_then(|mt| mt.get("parts"))
                    .and_then(|p| p.as_array())
                {
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                            let now = chrono::Local::now();
                            println!("[{}] 💬 {}", now.format("%H:%M:%S"), text.trim());
                            println!();
                        }
                    }
                }
            }
        }
    }

    sender_task.abort();
    Ok(())
}
