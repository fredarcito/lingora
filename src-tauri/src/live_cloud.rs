//! One native capture, WebSocket and independently cancellable output per live lane.
mod pcm;
mod recovery;
#[cfg(test)]
mod recovery_tests;
mod wire;
mod usage;
use usage::Usage;

use crate::{
    audio::{mix::Mix, LiveOutput},
    echo_cancel,
    pipeline::Direction,
    summary_cloud::{stored_key, Provider},
    system_audio,
};
use cpal::traits::{DeviceTrait, HostTrait};
use futures_util::SinkExt;
use recovery::{Health, Recovery};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tokio::{
    sync::{mpsc, watch},
    time::{timeout, Duration, Instant},
};
use tokio_tungstenite::tungstenite::Message;

type Result<T> = std::result::Result<T, &'static str>;
const MIC: &str = "Lingora Mic";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    direction: Direction,
    target: String,
    input: String,
    output: String,
    speak: bool,
    volume: f32,
    mix: Option<Mix>,
    #[serde(default)]
    source_app: String,
    #[serde(default)]
    mic_mode: echo_cancel::MicMode,
    consent: bool,
}

struct Control {
    direction: Direction,
    stop: watch::Sender<bool>,
    gain: watch::Sender<(f32, Option<Mix>)>,
}

#[derive(Default, Clone)]
pub struct Sessions(Arc<Mutex<Vec<Control>>>);

impl Sessions {
    pub fn stop_all(&self) {
        for run in self.0.lock().unwrap().iter() {
            run.stop.send_replace(true);
        }
    }
}

/// Debug builds read the key from the environment, then from the .env file in
/// `LINGORA_LIVE_ENV_FILE` or, by default, the checkout's root .env.
/// Only read the Gemini entry. Never import other providers' keys or write a copy.
fn development_key() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    for name in ["LINGORA_LIVE_GEMINI_KEY", "GEMINI_API_KEY"] {
        if let Ok(value) = std::env::var(name) {
            if !value.trim().is_empty() {
                return Some(value);
            }
        }
    }
    let file = std::env::var_os("LINGORA_LIVE_ENV_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env"));
    dotenvy::from_path_iter(file)
        .ok()?
        .flatten()
        .find(|(name, value)| name == "GEMINI_API_KEY" && !value.trim().is_empty())
        .map(|(_, value)| value)
}

async fn credential() -> Result<(String, &'static str)> {
    tokio::task::spawn_blocking(|| {
        stored_key(Provider::Gemini)
            .map(|key| (key, "keychain"))
            .or_else(|| development_key().map(|key| (key, "env")))
            .ok_or("missing")
    })
    .await
    .map_err(|_| "missing")?
}

#[tauri::command]
pub async fn live_key_status() -> &'static str {
    credential().await.map_or("none", |(_, source)| source)
}

#[tauri::command]
pub fn live_stop(state: tauri::State<'_, Sessions>, direction: Direction) {
    for run in state.0.lock().unwrap().iter().filter(|r| r.direction == direction) {
        run.stop.send_replace(true);
    }
}

#[tauri::command]
pub fn live_volume(state: tauri::State<'_, Sessions>, direction: Direction, volume: f32, mix: Option<Mix>) {
    for run in state.0.lock().unwrap().iter().filter(|r| r.direction == direction) {
        run.gain.send_replace((volume, mix));
    }
}

#[tauri::command]
pub fn live_start(
    window: tauri::Window,
    state: tauri::State<'_, Sessions>,
    options: Options,
    events: Channel<Value>,
) -> Result<()> {
    if !cfg!(target_os = "macos") || window.label() != "main" || !options.consent {
        return Err("access");
    }
    let sessions = state.inner().clone();
    let direction = options.direction;
    let (stop, mut stopped) = watch::channel(false);
    let (gain, mut volume) = watch::channel((options.volume, options.mix));
    let mut runs = sessions.0.lock().unwrap();
    if runs.iter().any(|r| r.direction == direction) {
        return Err("busy");
    }
    runs.push(Control { direction, stop, gain });
    drop(runs);
    tauri::async_runtime::spawn(async move {
        let result = run(options, &events, &mut stopped, &mut volume).await;
        sessions.0.lock().unwrap().retain(|r| r.direction != direction);
        let _ = events.send(json!({"type":"end","error":result.err()}));
    });
    Ok(())
}

struct Devices {
    _capture: Box<dyn Send>,
    rate: u32,
    output: Option<LiveOutput>,
}

fn default_name(output: bool) -> Option<String> {
    let host = cpal::default_host();
    (if output {
        host.default_output_device()
    } else {
        host.default_input_device()
    })?
    .name()
    .ok()
}

fn open(opts: Options, tx: mpsc::Sender<(Instant, Vec<f32>)>) -> Result<Devices> {
    let listen = opts.direction == Direction::RemoteToLocal;
    let output = if opts.speak {
        let name = if !listen {
            MIC.to_owned()
        } else if opts.output.is_empty() {
            default_name(true).ok_or("output")?
        } else {
            opts.output
        };
        if listen && name == MIC {
            return Err("output");
        }
        Some(LiveOutput::open(&name, opts.volume).map_err(|_| if listen { "output" } else { "virtual" })?)
    } else {
        None
    };
    let deliver = move |block| {
        let _ = tx.try_send((Instant::now(), block));
    };
    if listen {
        if opts.input != "system" {
            return Err("system");
        }
        #[cfg(target_os = "macos")]
        let capture = {
            let monitor = output.as_ref().zip(opts.mix).map(|(out, mix)| out.monitor(mix));
            system_audio::start_listen(deliver, monitor, &opts.source_app).map_err(|_| {
                if opts.source_app.is_empty() {
                    "system"
                } else {
                    "appMissing"
                }
            })?
        };
        #[cfg(not(target_os = "macos"))]
        let capture = system_audio::start(deliver).map_err(|_| "system")?;
        Ok(Devices {
            rate: capture.sample_rate,
            _capture: Box::new(capture),
            output,
        })
    } else {
        let name = if opts.input.is_empty() {
            default_name(false).ok_or("input")?
        } else {
            opts.input
        };
        if name == MIC || name.to_ascii_lowercase().contains("blackhole") {
            return Err("input");
        }
        // Keep the mic muted until the session is ready. Feed the virtual
        // device on the capture worker so network stalls cannot replay old speech.
        let monitor = output
            .as_ref()
            .zip(opts.mix)
            .map(|(out, mix)| out.monitor(Mix { original: 0., ..mix }));
        let mut phase = 0;
        let capture = echo_cancel::start_mode(&name, opts.mic_mode, move |block, rate| {
            if let Some(monitor) = &monitor {
                monitor.feed_mic(&block, rate, &mut phase);
            }
            deliver(block);
        })
        .map_err(|_| "input")?;
        Ok(Devices {
            rate: capture.sample_rate,
            _capture: Box::new(capture),
            output,
        })
    }
}

fn content(msg: &Value, output: Option<&LiveOutput>, events: &Channel<Value>) -> Result<bool> {
    let c = &msg["serverContent"];
    let interrupted = c["interrupted"] == true;
    if let Some(out) = output {
        if interrupted {
            out.clear();
        } else if let Some(parts) = c["modelTurn"]["parts"].as_array() {
            for data in parts.iter().filter_map(|p| p.get("inlineData")) {
                if !out.push(&wire::samples(data)?) {
                    return Err("backlog");
                }
            }
        }
    }
    let done = c["turnComplete"] == true || interrupted;
    let input = &c["inputTranscription"];
    let translated = &c["outputTranscription"];
    if done || input.is_object() || translated.is_object() {
        events
            .send(
                json!({"type":"text", "source":input["text"], "language":input["languageCode"],
            "translation":translated["text"], "done":done}),
            )
            .map_err(|_| "closed")?;
    }
    Ok(done)
}

async fn finish(socket: &mut wire::Socket, output: Option<&LiveOutput>, usage: &Usage<'_>, tail: &[u8]) {
    let _ = timeout(Duration::from_millis(750), async {
        if !tail.is_empty() && socket.send(wire::audio(tail)).await.is_ok() {
            usage.sent(tail.len());
        }
        let _ = socket.send(wire::end()).await;
        while let Ok(msg) = wire::next(socket).await {
            usage.received(&msg);
            if content(&msg, output, usage.events).unwrap_or(true) {
                break;
            }
        }
    })
    .await;
    let _ = timeout(Duration::from_millis(150), socket.close(None)).await;
}

/// Core Audio may stop delivering blocks while a player is paused. A closed
/// channel means capture ended. A quiet but open channel can resume at any time.
struct InputClock {
    poll_at: Instant,
    silence_at: Instant,
}

impl InputClock {
    fn new(now: Instant) -> Self {
        let first = now + Duration::from_secs(1);
        Self {
            poll_at: first,
            silence_at: first,
        }
    }

    async fn next(&mut self, rx: &mut mpsc::Receiver<(Instant, Vec<f32>)>, rate: u32) -> Result<Vec<f32>> {
        match tokio::time::timeout_at(self.poll_at, rx.recv()).await {
            Ok(Some((at, block))) => {
                if at.elapsed() > Duration::from_secs(1) {
                    return Err("offline");
                }
                *self = Self::new(Instant::now());
                Ok(block)
            }
            Ok(None) => Err("input"),
            Err(_) => {
                let now = Instant::now();
                self.poll_at = now + Duration::from_secs(1);
                if now < self.silence_at {
                    // Refresh the meter and service pending handovers without sending audio.
                    return Ok(Vec::new());
                }
                // Flush a partial packet, then send only 100 ms every 30 s while
                // callbacks are suspended. Gemini bills silence as input audio.
                self.silence_at = now + Duration::from_secs(30);
                Ok(vec![0.; (rate / 10) as usize])
            }
        }
    }
}

async fn run(
    opts: Options,
    events: &Channel<Value>,
    stopped: &mut watch::Receiver<bool>,
    volume: &mut watch::Receiver<(f32, Option<Mix>)>,
) -> Result<()> {
    let target = wire::target(&opts.target)?;
    let (secret, _) = tokio::select! {
        biased;
        _ = stopped.changed() => return Ok(()),
        result = credential() => result?,
    };
    supervise(
        opts,
        events,
        stopped,
        volume,
        target,
        || wire::connect(secret.trim(), target),
        open,
    )
    .await
}

type Volume = watch::Receiver<(f32, Option<Mix>)>;
type Blocks = mpsc::Receiver<(Instant, Vec<f32>)>;

// Keep the original capture and device handles pinned across reconnects.
// Reopening the system default could silently select a different microphone.
async fn supervise<F, Fut>(
    opts: Options,
    events: &Channel<Value>,
    stopped: &mut watch::Receiver<bool>,
    volume: &mut Volume,
    target: &'static str,
    connect: F,
    capture: impl FnOnce(Options, mpsc::Sender<(Instant, Vec<f32>)>) -> Result<Devices> + Send + 'static,
) -> Result<()>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<wire::Socket>>,
{
    let usage = Usage::new(events);
    let (tx, mut rx) = mpsc::channel(16);
    let speak = opts.direction == Direction::LocalToRemote;
    let mut open_once = Some(move || capture(opts, tx));
    let mut devices: Option<Devices> = None;
    let mut recovery = Recovery::default();
    let mut delay = Duration::ZERO;
    loop {
        let pause = delay;
        let dial = async {
            if !pause.is_zero() {
                tokio::time::sleep(pause).await;
            }
            connect().await
        };
        tokio::pin!(dial);
        let connected = loop {
            tokio::select! {
                biased;
                _ = stopped.changed() => return Ok(()),
                _ = volume.changed() => {
                    let (gain, mix) = *volume.borrow_and_update();
                    if !speak {
                        if let Some(out) = devices.as_ref().and_then(|d| d.output.as_ref()) { out.volume(gain, mix); }
                    }
                }
                result = &mut dial => break result,
            }
        };
        let error = match connected {
            Err(error) => error,
            Ok(mut socket) => {
                if let Some(open) = open_once.take() {
                    devices = Some(tokio::select! {
                        biased;
                        _ = stopped.changed() => return Ok(()),
                        ready = tokio::task::spawn_blocking(open) => ready.map_err(|_| "input")??,
                    });
                }
                let dev = devices.as_ref().unwrap();
                if dev.rate == 0 || rx.is_closed() {
                    return Err("input");
                }
                let output = dev.output.as_ref();
                if output.is_some_and(LiveOutput::failed) {
                    return Err("output");
                }
                // No pending audio, resampler history or partial packets may cross a gap.
                while rx.try_recv().is_ok() {}
                let mut encoder = pcm::Encoder::new(dev.rate);
                events
                    .send(json!({"type":"ready","recovered":!delay.is_zero()}))
                    .map_err(|_| "disconnected")?;
                if let Some(out) = output {
                    let (gain, mix) = *volume.borrow_and_update();
                    out.volume(gain, mix);
                }
                let result = stream(
                    &mut socket,
                    &mut encoder,
                    dev.rate,
                    &mut rx,
                    output,
                    &usage,
                    stopped,
                    volume,
                    target,
                    &connect,
                    &mut recovery,
                )
                .await;
                if let Some(out) = output {
                    if speak {
                        out.suspend_mic();
                    }
                    out.clear();
                }
                match result {
                    Ok(()) => {
                        drop(devices);
                        finish(&mut socket, None, &usage, &encoder.tail()).await;
                        return Ok(());
                    }
                    Err("closed") => return Ok(()),
                    Err(e) => e,
                }
            }
        };
        delay = recovery.retry(error)?;
        events
            .send(json!({"type":"reconnecting","attempt":recovery.attempts,"limit":recovery::DELAYS.len()}))
            .map_err(|_| "disconnected")?;
    }
}

async fn stream<F, Fut>(
    socket: &mut wire::Socket,
    encoder: &mut pcm::Encoder,
    rate: u32,
    rx: &mut Blocks,
    output: Option<&LiveOutput>,
    usage: &Usage<'_>,
    stopped: &mut watch::Receiver<bool>,
    volume: &mut Volume,
    target: &'static str,
    connect: &F,
    recovery: &mut Recovery,
) -> Result<()>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<wire::Socket>>,
{
    let events = usage.events;
    let mut health = Health::new(Instant::now(), target);
    let mut input = InputClock::new(Instant::now());
    let mut replacement = None;
    let mut deadline = None;
    let mut standby = None;
    let mut draining = None;
    let mut retries = 0;
    let mut last_clear: Option<Instant> = None;
    'stream: loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            _ = volume.changed() => {
                let (gain, mix) = *volume.borrow_and_update();
                if let Some(out) = output { out.volume(gain, mix); }
            }
            ready = async { replacement.as_mut().unwrap().await }, if replacement.is_some() => {
                replacement = None;
                match ready {
                    Ok(fresh) => standby = Some(fresh),
                    Err("offline" | "disconnected") if retries < 2 => {
                        retries += 1;
                        replacement = Some(Box::pin(connect()));
                    }
                    Err(error) => return Err(error),
                }
            }
            _ = async { draining.as_mut().unwrap().await }, if draining.is_some() => {
                draining = None;
                let _ = events.send(json!({"type":"text","done":true}));
            }
            msg = wire::next(socket), if draining.is_none() => {
                let msg = msg?;
                usage.received(&msg);
                health.received(Instant::now(), &msg, recovery);
                if let Some(go) = msg.get("goAway") {
                    if deadline.is_none() {
                        let seconds = go["timeLeft"].as_str().and_then(|s| s.trim_end_matches('s').parse::<f64>().ok())
                            .filter(|s| s.is_finite()).unwrap_or(5.);
                        deadline = Some(Instant::now() + Duration::from_secs_f64((seconds-2.).clamp(0., 8.)));
                        replacement = Some(Box::pin(connect()));
                    }
                }
                // A one-off playback backlog is local. Clear it and keep this
                // session. Persistent stalls require checking the device.
                match content(&msg, output, events) {
                    Err("backlog") => {
                        if last_clear.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
                            return Err("output");
                        }
                        last_clear = Some(Instant::now());
                        if let Some(out) = output { out.clear(); }
                        content(&msg, output, events).map_err(|e| if e == "backlog" { "output" } else { e })?;
                    }
                    result => { result?; }
                }
            }
            _ = tokio::time::sleep_until(health.deadline), if draining.is_none() => {
                health.ping(Instant::now())?;
                tokio::select! {
                    biased;
                    _ = stopped.changed() => break,
                    result = timeout(Duration::from_secs(2), socket.send(Message::Ping(Vec::new().into()))) => {
                        result.map_err(|_| "offline")?.map_err(|_| "disconnected")?;
                    }
                }
            }
            block = input.next(rx, rate) => {
                let block = block?;
                if output.is_some_and(LiveOutput::failed) { return Err("output"); }
                let level = (block.iter().map(|x| x*x).sum::<f32>() / block.len().max(1) as f32).sqrt();
                events.send(json!({"type":"meter","level":level})).map_err(|_| "closed")?;
                if standby.is_some() && (level < 0.001 || deadline.is_some_and(|d| Instant::now() >= d)) {
                    let mut old = std::mem::replace(socket, standby.take().unwrap());
                    health = Health::new(Instant::now(), target);
                    deadline = None;
                    retries = 0;
                    // Continue sending new audio while draining the old response.
                    // Do not display or play new output ahead of that tail.
                    draining = Some(Box::pin(async move {
                        finish(&mut old, output, usage, &[]).await;
                    }));
                }
                health.input(Instant::now(), level, block.len() as f32 / rate as f32, recovery)?;
                if block.is_empty() { continue; }
                for bytes in encoder.push(&block) {
                    // A stalled upload must not delay muting the original mic.
                    let send = timeout(Duration::from_secs(2), socket.send(wire::audio(&bytes)));
                    tokio::pin!(send);
                    loop {
                        tokio::select! {
                            biased;
                            _ = stopped.changed() => break 'stream,
                            _ = volume.changed() => {
                                let (gain, mix) = *volume.borrow_and_update();
                                if let Some(out) = output { out.volume(gain, mix); }
                            }
                            sent = &mut send => {
                                sent.map_err(|_| "offline")?.map_err(|_| "disconnected")?;
                                usage.sent(bytes.len());
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Opt-in paid smoke test. Only a fixed synthetic sentence leaves the Mac.
/// No device capture, stored recording, transcript or secret in the test output.
#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
#[ignore = "uses the user's Gemini key and paid audio tokens"]
async fn live_synthetic_smoke() {
    let (secret, _) = credential().await.expect("Gemini key unavailable");
    let speech = tokio::process::Command::new(
        std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("espeak-ng"),
    )
    .args([
        "--path=resources",
        "-v",
        "en",
        "--stdout",
        "Good morning. The train to London leaves at nine o'clock.",
    ])
    .output()
    .await
    .unwrap();
    assert!(speech.status.success());
    let mut reader = hound::WavReader::new(std::io::Cursor::new(speech.stdout)).unwrap();
    let mut encoder = pcm::Encoder::new(reader.spec().sample_rate);
    assert_eq!(reader.spec().channels, 1);
    let samples: Vec<_> = reader
        .samples::<i16>()
        .take(220500)
        .map_while(|v| v.ok())
        .map(|v| v as f32 / 32768.)
        .collect();
    let pcm: Vec<_> = encoder.push(&samples).into_iter().flatten().collect();
    assert!(pcm.len() > 32000);
    let socket = wire::connect(secret.trim(), "es").await.unwrap();
    let (mut write, mut read) = futures_util::StreamExt::split(socket);
    let send = async {
        for block in pcm.chunks(pcm::BYTES) {
            write.send(wire::audio(block)).await.map_err(|_| "send")?;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        write.send(wire::end()).await.map_err(|_| "end")
    };
    let receive = async {
        use futures_util::StreamExt;
        let (mut input, mut output, mut voice, mut turns) = (0, 0, 0, 0);
        let limit = Instant::now() + Duration::from_secs(18);
        while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(limit, read.next()).await {
            if frame.is_close() {
                break;
            }
            let Ok(msg) = serde_json::from_slice::<Value>(&frame.into_data()) else {
                continue;
            };
            let c = &msg["serverContent"];
            input += usize::from(c["inputTranscription"]["text"].is_string());
            output += usize::from(c["outputTranscription"]["text"].is_string());
            if let Some(parts) = c["modelTurn"]["parts"].as_array() {
                for data in parts.iter().filter_map(|p| p.get("inlineData")) {
                    assert!(!wire::samples(data).unwrap().is_empty());
                    voice += 1;
                }
            }
            turns += usize::from(c["turnComplete"] == true);
        }
        println!("input={input}, output={output}, voice={voice}, turnComplete={turns}");
        assert!(input > 0 && output > 0 && voice > 0);
    };
    let (sent, ()) = tokio::join!(send, receive);
    assert!(sent.is_ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn paused_capture_stays_alive_until_the_source_closes() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut clock = InputClock::new(Instant::now());
        let mut encoder = pcm::Encoder::new(44_100);
        let mut packets = 0;
        // Advance only the input deadlines, without sleeping or connecting to Google.
        for second in 1..=300 {
            clock.poll_at = Instant::now() - Duration::from_secs(1);
            clock.silence_at -= Duration::from_secs(1);
            let block = clock.next(&mut rx, 44_100).await.unwrap();
            let audio = encoder.push(&block);
            assert_eq!(audio.len(), usize::from((second - 1) % 30 == 0));
            assert!(audio.iter().flatten().all(|&byte| byte == 0));
            packets += audio.len();
        }
        assert_eq!(packets, 10);
        tx.send((Instant::now(), vec![0.5; 4410])).await.unwrap();
        let resumed = clock.next(&mut rx, 44_100).await.unwrap();
        assert!(encoder.push(&resumed)[0].iter().any(|&byte| byte != 0));
        drop(tx);
        assert_eq!(clock.next(&mut rx, 44_100).await, Err("input"));
    }

    #[test]
    fn interrupted_content_carries_both_transcripts_without_audio_in_ipc() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let events = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                sender.send(text).unwrap();
            }
            Ok(())
        });
        let msg = json!({"serverContent":{
            "interrupted":true,
            "inputTranscription":{"text":"Hi", "languageCode":"en"},
            "outputTranscription":{"text":"Hola"},
            "modelTurn":{"parts":[{"inlineData":{"data":"AA=="}}]}
        }});
        assert!(content(&msg, None, &events).unwrap());
        let event: Value = serde_json::from_str(&receiver.try_recv().unwrap()).unwrap();
        assert_eq!(
            event,
            json!({"type":"text","source":"Hi","language":"en","translation":"Hola","done":true})
        );
    }
}
