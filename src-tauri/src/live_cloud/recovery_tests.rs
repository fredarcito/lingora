//! Real WebSocket frames over loopback, a synthetic capture, no Google key or physical devices.
use super::*;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{tungstenite::protocol::Role, MaybeTlsStream, WebSocketStream};

async fn pair() -> (wire::Socket, WebSocketStream<TcpStream>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (client, server) = tokio::join!(TcpStream::connect(addr), listener.accept());
    let client = WebSocketStream::from_raw_socket(MaybeTlsStream::Plain(client.unwrap()), Role::Client, None).await;
    let server = WebSocketStream::from_raw_socket(server.unwrap().0, Role::Server, None).await;
    (client, server)
}

fn options() -> Options {
    Options {
        direction: Direction::LocalToRemote,
        target: "es".into(),
        input: String::new(),
        output: MIC.into(),
        speak: true,
        volume: 1.,
        mix: None,
        source_app: String::new(),
        mic_mode: Default::default(),
        consent: true,
    }
}

fn events() -> (Channel<Value>, mpsc::UnboundedReceiver<Value>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let channel = Channel::new(move |body| {
        if let tauri::ipc::InvokeResponseBody::Json(text) = body {
            let _ = tx.send(serde_json::from_str(&text).unwrap());
        }
        Ok(())
    });
    (channel, rx)
}

async fn event(rx: &mut mpsc::UnboundedReceiver<Value>, kind: &str) -> Value {
    timeout(Duration::from_secs(4), async {
        loop {
            let msg = rx.recv().await.unwrap();
            if msg["type"] == kind {
                return msg;
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn reconnect_keeps_capture_drops_old_audio_and_honors_terminal_errors() {
    let (a, mut first) = pair().await;
    let (b, mut second) = pair().await;
    let (events, mut received) = events();
    let (capture, started) = tokio::sync::oneshot::channel();
    let (_stop, mut stopped) = watch::channel(false);
    let (_gain, mut volume) = watch::channel((1., None));
    let task = tokio::spawn(async move {
        let sockets = Mutex::new([a, b].into_iter());
        supervise(
            options(),
            &events,
            &mut stopped,
            &mut volume,
            "es",
            || std::future::ready(Ok(sockets.lock().unwrap().next().expect("unexpected reconnect"))),
            move |_, tx| {
                capture.send(tx.clone()).unwrap();
                Ok(Devices {
                    rate: 16_000,
                    _capture: Box::new(tx),
                    output: None,
                })
            },
        )
        .await
    });
    let audio = started.await.unwrap();
    assert_eq!(event(&mut received, "ready").await["recovered"], false);
    audio.send((Instant::now(), vec![0.7; 800])).await.unwrap();
    event(&mut received, "meter").await;
    first
        .send(Message::text(
            r#"{"serverContent":{"inputTranscription":{"text":"Hi"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(event(&mut received, "text").await["source"], "Hi");
    drop(first);
    assert_eq!(event(&mut received, "reconnecting").await["attempt"], 1);
    audio.send((Instant::now(), vec![0.7; 1600])).await.unwrap();
    assert_eq!(event(&mut received, "ready").await["recovered"], true);
    audio.send((Instant::now(), vec![0.; 1600])).await.unwrap();
    let packet = timeout(Duration::from_secs(2), wire::next(&mut second))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        packet,
        serde_json::from_slice::<Value>(&wire::audio(&[0; 3200]).into_data()).unwrap()
    );
    second.send(Message::text(r#"{"error":{"code":429}}"#)).await.unwrap();
    assert_eq!(
        timeout(Duration::from_secs(1), task).await.unwrap().unwrap(),
        Err("quota")
    );
    assert!(audio.is_closed());
    // The discarded partial packet and speech during backoff never left this lane.
    assert_eq!(event(&mut received, "usage").await, json!({"type":"usage","input":1600,"output":0}));
}

#[tokio::test]
async fn manual_stop_cancels_backoff_before_opening_capture() {
    let (events, mut received) = events();
    let (stop, mut stopped) = watch::channel(false);
    let (_gain, mut volume) = watch::channel((1., None));
    let task = tokio::spawn(async move {
        supervise(
            options(),
            &events,
            &mut stopped,
            &mut volume,
            "es",
            || std::future::ready(Err("offline")),
            |_, _| panic!("unexpected device open"),
        )
        .await
    });
    event(&mut received, "reconnecting").await;
    stop.send_replace(true);
    assert_eq!(
        timeout(Duration::from_millis(500), task).await.unwrap().unwrap(),
        Ok(())
    );
}
