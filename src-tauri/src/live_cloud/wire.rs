//! Gemini Live Translate protocol. Never propagate raw errors or URLs to logs or IPC.
use super::Result;
use crate::config::Lang;
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Error, Message},
    MaybeTlsStream, WebSocketStream,
};

pub type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

pub fn target(code: &str) -> Result<&'static str> {
    match Lang::from_code(code).ok_or("language")?.info().code {
        "zh" => Ok("zh-Hans"),
        "zh-hant" => Ok("zh-Hant"),
        "tl" => Ok("fil"),
        "pt" => Ok("pt-BR"),
        "yue" | "bo" => Err("language"),
        other => Ok(other),
    }
}

/// Omitting speechConfig enables instant voice replication on both lanes.
fn setup(target: &str) -> Value {
    json!({"setup":{
        "model":"models/gemini-4-live-translate",
        "inputAudioTranscription":{}, "outputAudioTranscription":{},
        "generationConfig":{
            "responseModalities":["AUDIO"],
            "translationConfig":{"targetLanguageCode":target,"echoTargetLanguage":false}
        }
    }})
}

fn status(code: u64) -> &'static str {
    match code {
        400 | 401 => "invalid",
        402 | 403 | 404 => "access",
        429 => "quota",
        408 => "offline",
        400..=499 => "protocol",
        _ => "disconnected",
    }
}

pub async fn connect(key: &str, target: &str) -> Result<Socket> {
    let mut url = reqwest::Url::parse("wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent").map_err(|_| "offline")?;
    url.query_pairs_mut().append_pair("key", key);
    timeout(Duration::from_secs(12), async {
        let (socket, _) = connect_async(url.as_str()).await.map_err(|e| match e {
            Error::Http(response) => status(response.status().as_u16() as u64),
            _ => "offline",
        })?;
        handshake(socket, target).await
    })
    .await
    .map_err(|_| "offline")?
}

async fn handshake<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut socket: WebSocketStream<S>,
    target: &str,
) -> Result<WebSocketStream<S>> {
    socket
        .send(Message::text(setup(target).to_string()))
        .await
        .map_err(|_| "offline")?;
    loop {
        let msg = next(&mut socket).await?;
        if msg.get("setupComplete").is_some() {
            return Ok(socket);
        }
        if msg.get("goAway").is_some() {
            return Err("disconnected");
        }
    }
}

pub async fn next<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    socket: &mut WebSocketStream<S>,
) -> Result<Value> {
    loop {
        let frame = socket.next().await.ok_or("disconnected")?.map_err(|_| "disconnected")?;
        match frame {
            Message::Close(Some(c)) => {
                let reason = c.reason.to_ascii_lowercase();
                return Err(if reason.contains("api key") || reason.contains("api_key") {
                    "invalid"
                } else if reason.contains("quota") || reason.contains("resource_exhausted") {
                    "quota"
                } else if reason.contains("permission") || reason.contains("billing") {
                    "access"
                } else if reason.contains("idle")
                    || reason.contains("timeout")
                    || reason.contains("timed out")
                    || reason.contains("inactivity")
                    || reason.contains("session expired")
                {
                    "disconnected"
                } else if matches!(u16::from(c.code), 1002 | 1003 | 1007 | 1008 | 1009) {
                    "protocol"
                } else {
                    "disconnected"
                });
            }
            Message::Close(None) => return Err("disconnected"),
            Message::Pong(_) => return Ok(Value::Null),
            Message::Text(_) | Message::Binary(_) => {
                let v: Value = serde_json::from_slice(&frame.into_data()).map_err(|_| "protocol")?;
                if let Some(error) = v.get("error") {
                    return Err(match error["status"].as_str() {
                        Some("RESOURCE_EXHAUSTED") => "quota",
                        Some("UNAUTHENTICATED" | "INVALID_ARGUMENT") => "invalid",
                        Some("PERMISSION_DENIED") => "access",
                        _ => status(error["code"].as_u64().unwrap_or_default()),
                    });
                }
                return Ok(v);
            }
            _ => continue,
        }
    }
}

pub fn audio(bytes: &[u8]) -> Message {
    Message::text(
        json!({"realtimeInput":{"audio":{"data":STANDARD.encode(bytes),"mimeType":"audio/pcm;rate=16000"}}})
            .to_string(),
    )
}

pub fn end() -> Message {
    Message::text(json!({"realtimeInput":{"audioStreamEnd":true}}).to_string())
}

pub fn samples(part: &Value) -> Result<Vec<f32>> {
    let mime = part["mimeType"].as_str().unwrap_or("audio/pcm;rate=24000");
    if !mime.starts_with("audio/pcm") || (mime.contains("rate=") && !mime.contains("rate=24000")) {
        return Err("protocol");
    }
    let bytes = STANDARD
        .decode(part["data"].as_str().ok_or("protocol")?)
        .map_err(|_| "protocol")?;
    if bytes.len() % 2 != 0 {
        return Err("protocol");
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[test]
    fn mirrors_the_speaker_without_a_voice_override() {
        for target in ["es", "en"] {
            let setup = setup(target);
            let config = &setup["setup"]["generationConfig"];
            assert_eq!(config["responseModalities"], json!(["AUDIO"]));
            assert_eq!(config["translationConfig"]["targetLanguageCode"], target);
            assert!(config.get("speechConfig").is_none());
        }
    }

    #[test]
    fn maps_app_languages() {
        for lang in Lang::all() {
            let code = lang.info().code;
            assert_eq!(target(code).is_ok(), !matches!(code, "yue" | "bo"));
        }
        assert_eq!(target("ZH-HANT"), Ok("zh-Hant"));
        assert_eq!(target("PT"), Ok("pt-BR"));
        assert_eq!(target("TL"), Ok("fil"));
        assert_eq!(target("ZH"), Ok("zh-Hans"));
        assert!(target("unknown").is_err());
    }

    #[test]
    fn terminal_errors_are_not_treated_as_network_failures() {
        for (code, expected) in [
            (400, "invalid"),
            (401, "invalid"),
            (403, "access"),
            (429, "quota"),
            (408, "offline"),
            (503, "disconnected"),
        ] {
            assert_eq!(status(code), expected);
        }
    }

    #[tokio::test]
    async fn distinguish_idle_close_from_denied_access() {
        use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
        for (reason, expected) in [
            ("Idle timeout", "disconnected"),
            ("Permission denied", "access"),
            ("Policy violation", "protocol"),
        ] {
            let (a, b) = tokio::io::duplex(1024);
            let mut client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
            let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
            server
                .close(Some(CloseFrame {
                    code: CloseCode::Policy,
                    reason: reason.into(),
                }))
                .await
                .unwrap();
            assert_eq!(next(&mut client).await, Err(expected));
        }
    }

    #[tokio::test]
    async fn pong_is_visible_to_the_heartbeat() {
        let (a, b) = tokio::io::duplex(1024);
        let mut client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        server.send(Message::Pong(Vec::new().into())).await.unwrap();
        assert_eq!(
            timeout(Duration::from_secs(1), next(&mut client))
                .await
                .unwrap()
                .unwrap(),
            Value::Null
        );
    }

    #[test]
    fn decode_pcm() {
        assert_eq!(samples(&json!({"data":"AIAAAA=="})).unwrap(), [-1., 0.]);
        assert!(samples(&json!({"data":"AA=="})).is_err());
        assert!(samples(&json!({"data":"!?"})).is_err());
    }

    #[tokio::test]
    async fn waits_for_ready_and_reads_binary_json() {
        let (a, b) = tokio::io::duplex(16384);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        let worker = tokio::spawn(async move {
            let mut s = handshake(client, "es").await.unwrap();
            s.send(audio(&[0; 3200])).await.unwrap();
            s.send(end()).await.unwrap();
            next(&mut s).await
        });
        assert_eq!(next(&mut server).await.unwrap(), setup("es"));
        assert!(timeout(Duration::from_millis(15), server.next()).await.is_err());
        server
            .send(Message::binary(br#"{"setupComplete":{}}"#.to_vec()))
            .await
            .unwrap();
        let packet = next(&mut server).await.unwrap();
        assert_eq!(
            STANDARD
                .decode(packet["realtimeInput"]["audio"]["data"].as_str().unwrap())
                .unwrap()
                .len(),
            3200
        );
        assert_eq!(
            next(&mut server).await.unwrap()["realtimeInput"]["audioStreamEnd"],
            true
        );
        server
            .send(Message::text(r#"{"error":{"code":429,"message":"sensitive"}}"#))
            .await
            .unwrap();
        assert_eq!(worker.await.unwrap(), Err("quota"));
    }
}
