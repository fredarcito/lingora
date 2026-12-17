//! Apple Silicon note taking. One isolated MLX process serves both input
//! lanes. Dropping the process releases Metal allocations before a summary.
use serde::{Deserialize, Serialize};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::timeout,
};

pub const ENABLED: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));
const WORKER: &str = include_str!("notes_asr.py");
const MAX_BYTES: usize = 12 * 16000 * 4;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize, Serialize)]
pub struct Word {
    text: String,
    start: f32,
    end: f32,
}

struct Worker {
    _lease: Option<tokio::sync::RwLockReadGuard<'static, ()>>,
    process: Child,
    input: ChildStdin,
    output: ChildStdout,
}

impl Worker {
    async fn open(root: &Path, environment: &str) -> Result<Self> {
        let python = root.join(environment).join("bin/python");
        let model = root.join("model");
        if !python.is_file() || !model.join("model.safetensors").is_file() {
            return Err("missing");
        }
        let mut process = Command::new(python)
            .args(["-I", "-B", "-u", "-c", WORKER])
            .arg(model)
            .current_dir(root)
            .env_clear()
            .env("HOME", std::env::var_os("HOME").ok_or("missing")?)
            .env("PATH", "/usr/bin:/bin")
            .env("HF_HUB_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("TOKENIZERS_PARALLELISM", "false")
            .env("OMP_NUM_THREADS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "startup")?;
        let input = process.stdin.take().ok_or("startup")?;
        let output = process.stdout.take().ok_or("startup")?;
        let mut worker = Self {
            _lease: None,
            process,
            input,
            output,
        };
        if worker.read().await? != br#""ready""# {
            return Err("startup");
        }
        Ok(worker)
    }

    async fn read(&mut self) -> Result<Vec<u8>> {
        let n = self.output.read_u32_le().await.map_err(|_| "stopped")? as usize;
        if !(1..=65536).contains(&n) {
            return Err("invalid");
        }
        let mut reply = vec![0; n];
        self.output.read_exact(&mut reply).await.map_err(|_| "stopped")?;
        Ok(reply)
    }

    async fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Word>> {
        self.input
            .write_u32_le(bytes.len() as u32)
            .await
            .map_err(|_| "stopped")?;
        self.input.write_all(bytes).await.map_err(|_| "stopped")?;
        let words: Vec<Word> = serde_json::from_slice(&self.read().await?).map_err(|_| "invalid")?;
        let seconds = bytes.len() as f32 / 64000.;
        if words
            .iter()
            .any(|w| w.start < 0. || w.start > w.end || w.end > seconds + 0.001)
        {
            return Err("invalid");
        }
        Ok(words)
    }
}

#[derive(Clone, Default)]
pub struct Engine(std::sync::Arc<Mutex<Option<Worker>>>);

impl Engine {
    async fn prepare(&self, root: &Path) -> Result<()> {
        let mut slot = self.0.lock().await;
        if let Some(worker) = slot.as_mut() {
            if matches!(worker.process.try_wait(), Ok(None)) {
                return Ok(());
            }
        }
        *slot = None;
        let lease = crate::notes_install::ACCESS.try_read().map_err(|_| "busy")?;
        if !crate::notes_install::installed(root) {
            return Err("missing");
        }
        let mut worker = timeout(Duration::from_secs(45), Worker::open(root, "venv"))
            .await
            .map_err(|_| "startup")??;
        worker._lease = Some(lease);
        *slot = Some(worker);
        Ok(())
    }

    async fn recognize(&self, bytes: &[u8]) -> Result<Vec<Word>> {
        if bytes.is_empty() || bytes.len() % 4 != 0 || bytes.len() > MAX_BYTES {
            return Err("invalid");
        }
        let mut slot = self.0.lock().await;
        // Cancellation or a timeout must discard the whole pipe. A stale reply
        // from the microphone must never be attributed to the other lane.
        let mut worker = slot.take().ok_or("stopped")?;
        let result = timeout(Duration::from_secs(12), worker.decode(bytes))
            .await
            .map_err(|_| "timeout")??;
        *slot = Some(worker);
        Ok(result)
    }

    pub async fn release(&self) {
        let mut slot = self.0.lock().await;
        if let Some(mut worker) = slot.take() {
            drop(worker.input);
            if !matches!(timeout(Duration::from_secs(2), worker.process.wait()).await, Ok(Ok(_))) {
                let _ = worker.process.kill().await;
            }
        }
    }
}

/// The installer holds the exclusive lease while checking the actual offline worker.
pub(crate) async fn probe(root: &Path, environment: &str) -> bool {
    let Ok(Ok(worker)) = timeout(Duration::from_secs(60), Worker::open(root, environment)).await else {
        return false;
    };
    drop(worker.input);
    let mut process = worker.process;
    matches!(timeout(Duration::from_secs(8), process.wait()).await, Ok(Ok(status)) if status.success())
}

#[tauri::command]
pub async fn notes_asr_start(
    window: tauri::Window,
    state: tauri::State<'_, crate::AppState>,
    engine: tauri::State<'_, Engine>,
) -> Result<()> {
    if window.label() != "main" || !ENABLED {
        return Err("unsupported");
    }
    state.listener.release().await;
    let root = crate::notes_install::root();
    engine.prepare(&root).await
}

#[tauri::command]
pub async fn notes_asr_listen(
    window: tauri::Window,
    engine: tauri::State<'_, Engine>,
    request: tauri::ipc::Request<'_>,
) -> Result<Vec<Word>> {
    if window.label() != "main" {
        return Err("unsupported");
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("invalid");
    };
    engine.recognize(bytes).await
}

#[tauri::command]
pub async fn notes_asr_stop(engine: tauri::State<'_, Engine>) -> Result<()> {
    engine.release().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_bad_audio_and_never_starts_on_late_packets() {
        let engine = Engine::default();
        for bytes in [vec![], vec![0; 3], vec![0; MAX_BYTES + 4]] {
            assert_eq!(engine.recognize(&bytes).await.err(), Some("invalid"));
        }
        assert_eq!(engine.recognize(&[0; 4]).await.err(), Some("stopped"));
        assert_eq!(
            engine.prepare(Path::new("/nonexistent/lingora")).await.err(),
            Some("missing")
        );
        engine.release().await;
    }

    #[tokio::test]
    #[ignore = "requires installed offline MLX runtime and a test WAV"]
    async fn real_notes_worker() {
        let root = std::env::var_os("LINGORA_ASR_TEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(crate::notes_install::root);
        let mut wav = hound::WavReader::open(std::env::var("LINGORA_TEST_WAV").unwrap()).unwrap();
        assert_eq!(wav.spec().sample_rate, 16000);
        let audio: Vec<u8> = wav
            .samples::<i16>()
            .flat_map(|v| (v.unwrap() as f32 / 32768.).to_le_bytes())
            .collect();
        let engine = Engine::default();
        let (a, b) = tokio::join!(engine.prepare(&root), engine.prepare(&root));
        a.unwrap();
        b.unwrap();
        assert!(crate::notes_install::exclusive().is_err());
        let pid = engine.0.lock().await.as_ref().unwrap().process.id();
        let silence = vec![0; 64000];
        let (a, b) = tokio::join!(engine.recognize(&audio), engine.recognize(&silence));
        let words = a.unwrap();
        assert!(words.iter().any(|w| w.text.contains("pajarita")));
        assert!(words.windows(2).all(|w| w[0].start <= w[1].start));
        assert!(b.unwrap().is_empty());
        assert_eq!(pid, engine.0.lock().await.as_ref().unwrap().process.id());
        engine.release().await;
        assert!(engine.0.lock().await.is_none());
        assert!(crate::notes_install::exclusive().is_ok());
        assert!(engine.recognize(&audio).await.is_err());
    }
}
