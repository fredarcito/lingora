//! Model downloads, with progress and resuming.
//!
//! It downloads to `<destination>.part` and renames when done. If the download
//! is cut (no connection, the app was closed), the next one continues from what
//! was already there with a `Range` request.

use crate::config::Settings;
use crate::error::{Error, Result};
use crate::listener::Engine;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// The models that are downloaded. Their `id` is that of their check in the
/// diagnostics (`doctor.rs`), so the same button works in both places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Listener,
    NotesAsr,
    SenseVoice,
    Translator,
    Voice,
    Speakers,
    /// Optional: downloaded from a note the first time a summary is asked for.
    Summary,
    /// A light voice (`piper.rs`), downloaded from the lane's voice menu.
    Piper(&'static crate::piper::PiperModel),
    /// Your voice (`own_voice.rs`), downloaded from Settings → Speak.
    OwnVoice,
}

impl Model {
    /// The models Welcome and Diagnostics know about.
    pub const ALL: [Model; 6] = [Model::Listener, Model::Translator, Model::Voice, Model::SenseVoice, Model::Speakers, Model::Summary];

    pub fn setup() -> impl Iterator<Item = Model> {
        Model::ALL.into_iter().chain(crate::notes_asr::ENABLED.then_some(Model::NotesAsr))
    }

    /// Everything that can be downloaded: `ALL`, the light voices and your voice.
    pub fn every() -> impl Iterator<Item = Model> {
        Model::setup().chain(crate::piper::models().iter().map(Model::Piper)).chain([Model::OwnVoice])
    }

    pub fn id(self) -> &'static str {
        match self {
            Model::NotesAsr => crate::notes_install::ID,
            Model::Listener => crate::doctor::LISTENER_CHECK,
            Model::SenseVoice => crate::doctor::SENSE_VOICE_CHECK,
            Model::Translator => crate::doctor::TRANSLATOR_CHECK,
            Model::Voice => crate::doctor::VOICE_CHECK,
            Model::Speakers => crate::doctor::SPEAKERS_CHECK,
            // Not in the diagnostics: it is optional and asked for from the note.
            Model::Summary => "summary",
            Model::Piper(m) => &m.id,
            Model::OwnVoice => "own_voice",
        }
    }

    pub fn from_id(id: &str) -> Option<Model> {
        Model::every().find(|m| m.id() == id)
    }

    /// Without it nothing can start: listening and translating.
    pub fn required(self) -> bool {
        matches!(self, Model::Listener | Model::Translator)
    }

    /// Approximate size of the download, to show it before starting.
    pub fn approx_bytes(self) -> u64 {
        match self {
            Model::NotesAsr => crate::notes_install::BYTES,
            Model::Listener => 487_000_000,
            Model::SenseVoice => 165_000_000,
            Model::Translator => 1_312_000_000,
            Model::Voice => 145_000_000,
            Model::Speakers => 39_600_000,
            Model::Summary => crate::summarizer::MODEL_BYTES,
            Model::Piper(m) => m.bytes,
            Model::OwnVoice => crate::own_voice::MODEL_BYTES,
        }
    }

    /// Folder (or file, for translation, people and the summary) where it ends up installed.
    fn dest(self, settings: &Settings) -> PathBuf {
        match self {
            Model::NotesAsr => crate::notes_install::root(),
            Model::Listener => settings.listener_model_dir.clone(),
            Model::SenseVoice => settings.sense_voice_model_dir.clone(),
            Model::Translator => settings.translator_model.clone(),
            Model::Voice => settings.tts_model_dir.clone(),
            Model::Speakers => settings.speaker_model.clone(),
            Model::Summary => crate::summarizer::model_path(),
            Model::Piper(m) => crate::piper::dir(m),
            Model::OwnVoice => crate::own_voice::model_dir(),
        }
    }

    pub fn is_installed(self, settings: &Settings) -> bool {
        let dest = self.dest(settings);
        match self {
            Model::NotesAsr => crate::notes_install::installed(&dest),
            Model::Listener => Engine::Parakeet.is_installed(&dest),
            Model::SenseVoice => Engine::SenseVoice.is_installed(&dest),
            Model::Translator => crate::translator::LocalTranslator::is_installed(&dest),
            Model::Voice => crate::tts::TtsEngine::is_installed(&dest),
            Model::Speakers => crate::speakers::Speakers::is_installed(&dest),
            Model::Summary => crate::summarizer::is_installed(&dest),
            Model::Piper(m) => crate::piper::is_installed(m),
            Model::OwnVoice => crate::own_voice::is_installed(&dest),
        }
    }

    /// There is a half-finished download that can be resumed.
    pub fn is_partial(self, settings: &Settings) -> bool {
        if self == Model::NotesAsr {
            return self.dest(settings).is_dir() && !self.is_installed(settings);
        }
        partial(&self.download_path(settings)).exists()
    }

    fn url(self) -> String {
        match self {
            Model::NotesAsr => unreachable!("multi-file download"),
            Model::Listener => asr_url(Engine::Parakeet.model_name()),
            Model::SenseVoice => asr_url(Engine::SenseVoice.model_name()),
            Model::Translator => crate::translator::MODEL_URL.to_string(),
            Model::Speakers => crate::speakers::MODEL_URL.to_string(),
            Model::Summary => crate::summarizer::MODEL_URL.to_string(),
            Model::Voice => {
                format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/{}.tar.bz2", crate::tts::MODEL_NAME)
            }
            Model::Piper(m) => format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/{}.tar.bz2", m.folder),
            Model::OwnVoice => {
                format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/{}.tar.bz2", crate::own_voice::MODEL_NAME)
            }
        }
    }

    /// What is downloaded: the compressed file next to the model's
    /// folder, or the model itself if it is a single file.
    fn download_path(self, settings: &Settings) -> PathBuf {
        let dest = self.dest(settings);
        if self.single_file() {
            return dest;
        }
        let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        dest.with_file_name(format!("{name}.tar.bz2"))
    }

    /// It is published as a single file, uncompressed.
    fn single_file(self) -> bool {
        matches!(self, Model::Translator | Model::Speakers | Model::Summary)
    }

    /// Folder the compressed file carries (its name in the release).
    fn archive_root(self) -> &'static str {
        match self {
            Model::Listener => Engine::Parakeet.model_name(),
            Model::SenseVoice => Engine::SenseVoice.model_name(),
            Model::Voice => crate::tts::MODEL_NAME,
            Model::Piper(m) => &m.folder,
            Model::OwnVoice => crate::own_voice::MODEL_NAME,
            Model::NotesAsr | Model::Translator | Model::Speakers | Model::Summary => "",
        }
    }

    /// Only this is extracted from the compressed file; empty = everything.
    fn keep(self) -> Vec<String> {
        match self {
            Model::Voice => crate::tts::FILES.iter().map(|f| format!("{}/{f}", self.archive_root())).collect(),
            Model::Piper(m) => crate::piper::files(m),
            Model::OwnVoice => crate::own_voice::FILES.iter().map(|f| format!("{}/{f}", self.archive_root())).collect(),
            _ => Vec::new(),
        }
    }
}

fn asr_url(name: &str) -> String {
    format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{name}.tar.bz2")
}

fn partial(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// Downloads and installs the model. `progress` receives (bytes downloaded, total).
pub async fn download(model: Model, settings: &Settings, progress: &(dyn Fn(u64, u64) + Send + Sync)) -> Result<()> {
    if model == Model::NotesAsr {
        return crate::notes_install::install(&model.dest(settings), &|done, total, _| progress(done, total)).await;
    }
    let failed = |what: &str| Error::Download(format!("No se pudo {what}. Revisa la conexión y vuelve a intentarlo: seguirá donde lo dejó."));
    let target = model.download_path(settings);
    tracing::info!("descargando {:?} en {}", model, target.display());
    fetch(&model.url(), &target, progress).await.map_err(|e| {
        tracing::warn!("descarga de {model:?}: {e}");
        failed("completar la descarga")
    })?;
    if !model.single_file() {
        let ok = extract(&target, &model.keep()).await;
        let _ = tokio::fs::remove_file(&target).await;
        if !ok {
            return Err(failed("descomprimir la descarga"));
        }
        // The archive carries its own folder; if the configured one has a
        // different name (environment variables), it is moved into place.
        let dest = model.dest(settings);
        let unpacked = target.with_file_name(model.archive_root());
        if unpacked != dest {
            let _ = tokio::fs::remove_dir_all(&dest).await;
            tokio::fs::rename(&unpacked, &dest).await?;
        }
    }
    if !model.is_installed(settings) {
        return Err(failed("instalar la descarga"));
    }
    Ok(())
}

/// Downloads `url` into `dest`, continuing from `dest.part` if it exists.
pub(crate) async fn fetch(url: &str, dest: &Path, progress: &(dyn Fn(u64, u64) + Send + Sync)) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = partial(dest);
    let mut have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| Error::Audio(e.to_string()))?;
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(|e| Error::Audio(e.to_string()))?;
    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // What was already there was the whole file.
        tokio::fs::rename(&part, dest).await?;
        return Ok(());
    }
    if !status.is_success() {
        return Err(Error::Audio(format!("HTTP {status}")));
    }
    // Without a 206 the server sends the whole file: it starts from scratch.
    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        have = 0;
    }
    let total = have + response.content_length().unwrap_or(0);
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(&part)
        .await?;
    progress(have, total);
    let mut reported = std::time::Instant::now();
    while let Some(chunk) = response.chunk().await.map_err(|e| Error::Audio(e.to_string()))? {
        file.write_all(&chunk).await?;
        have += chunk.len() as u64;
        if reported.elapsed() >= std::time::Duration::from_millis(200) {
            progress(have, total);
            reported = std::time::Instant::now();
        }
    }
    file.flush().await?;
    drop(file);
    progress(have, total.max(have));
    tokio::fs::rename(&part, dest).await?;
    Ok(())
}

/// Unpacks a `.tar.bz2` into its folder; `only` limits what is extracted.
#[cfg(not(windows))]
async fn extract(archive: &Path, only: &[String]) -> bool {
    let Some(parent) = archive.parent() else { return false };
    tokio::process::Command::new("tar")
        .arg("xjf")
        .arg(archive)
        .arg("-C")
        .arg(parent)
        .args(only)
        .stdout(std::process::Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Windows: its `tar` has no bzip2 ("unable to run program bzip2 -d"). The bzip2 is
/// decompressed in Rust to a temporary `.tar`, which `tar` can extract.
#[cfg(windows)]
async fn extract(archive: &Path, only: &[String]) -> bool {
    let Some(parent) = archive.parent() else { return false };
    let tar_path = archive.with_extension("");
    let (src, dst) = (archive.to_path_buf(), tar_path.clone());
    let unpacked = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let mut input = bzip2::read::BzDecoder::new(std::fs::File::open(src)?);
        std::io::copy(&mut input, &mut std::fs::File::create(dst)?)?;
        Ok(())
    })
    .await;
    if !matches!(unpacked, Ok(Ok(()))) {
        let _ = tokio::fs::remove_file(&tar_path).await;
        return false;
    }
    let ok = tokio::process::Command::new("tar")
        .creation_flags(crate::phonemizer::CREATE_NO_WINDOW)
        .arg("xf")
        .arg(&tar_path)
        .arg("-C")
        .arg(parent)
        .args(only)
        .stdout(std::process::Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = tokio::fs::remove_file(&tar_path).await;
    ok
}

/// Something downloaded that is on disk, for Settings → Disk space: a current
/// model, or what an older version left behind (a replaced model).
#[derive(Debug, serde::Serialize)]
pub struct OnDisk {
    /// The model's id (`Model::id`) or, for a leftover, its file or folder name.
    pub id: String,
    /// A leftover that nothing uses any more.
    pub obsolete: bool,
    /// What a leftover was, when known (`"translator"`, `"voice"`); empty if not.
    pub was: &'static str,
    /// Without it Lingora can't listen or translate.
    pub required: bool,
    /// Only a download left halfway (current models).
    pub partial: bool,
    pub bytes: u64,
}

impl Model {
    /// Everything of this model that can be on disk: the installed model, the
    /// archive and a download left halfway.
    fn paths(self, settings: &Settings) -> Vec<PathBuf> {
        let dest = self.dest(settings);
        if self == Model::NotesAsr { return vec![dest]; }
        let download = self.download_path(settings);
        let mut out = vec![partial(&download), dest];
        if !self.single_file() {
            out.push(download);
        }
        out
    }
}

/// What is downloaded: the current models (installed or halfway) and the
/// leftovers in the models folder.
pub fn on_disk(settings: &Settings) -> Vec<OnDisk> {
    let mut out: Vec<OnDisk> = Model::every()
        .filter_map(|m| {
            let bytes: u64 = m.paths(settings).iter().map(|p| size(p)).sum();
            (bytes > 0).then(|| OnDisk {
                id: m.id().to_string(),
                obsolete: false,
                was: "",
                required: m.required(),
                partial: !m.is_installed(settings),
                bytes,
            })
        })
        .collect();
    out.extend(leftovers(&crate::config::models_dir(), settings).into_iter().map(|(name, path)| OnDisk {
        was: previous(&name),
        id: name,
        obsolete: true,
        required: false,
        partial: false,
        bytes: size(&path),
    }));
    out
}

/// Deletes a current model (with its archive and any half download) or a
/// leftover, by the id `on_disk` gave. Nothing outside the models folder: a
/// leftover must be one `on_disk` lists.
pub fn remove(id: &str, settings: &Settings) -> Result<()> {
    remove_in(&crate::config::models_dir(), id, settings)
}

fn remove_in(dir: &Path, id: &str, settings: &Settings) -> Result<()> {
    // The notes runtime predates the model manager. Own only its dedicated
    // directory next to models/, never the adjacent user notes or settings.
    let _lease;
    let paths = match Model::from_id(id) {
        Some(Model::NotesAsr) => {
            _lease = crate::notes_install::exclusive()?;
            vec![dir.with_file_name("notes-asr")]
        }
        Some(m) => m.paths(settings),
        None => leftovers(dir, settings)
            .into_iter()
            .filter(|(name, _)| name == id)
            .map(|(_, path)| path)
            .collect(),
    };
    if paths.is_empty() {
        return Err(Error::Download(format!("no hay nada descargado con el nombre {id}")));
    }
    for path in paths {
        let gone = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        match gone {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::Download(format!("no se pudo borrar {}: {e}", path.display())));
            }
            _ => {}
        }
    }
    Ok(())
}

/// What is in `dir` that no current model uses: a model an update replaced,
/// with no list to keep up to date. Hidden files (`.DS_Store`) don't count.
fn leftovers(dir: &Path, settings: &Settings) -> Vec<(String, PathBuf)> {
    let current: Vec<PathBuf> = Model::every().flat_map(|m| m.paths(settings)).collect();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(name, path)| !name.starts_with('.') && !current.contains(path))
        .collect();
    out.sort();
    out
}

/// What a leftover was, by the names past versions used. Unknown ones are
/// still listed, as "from an older version".
fn previous(name: &str) -> &'static str {
    if name.starts_with("Hy-MT2") {
        "translator"
    } else if name.starts_with("kokoro") || name.starts_with("vits-piper-") {
        "voice"
    } else {
        ""
    }
}

/// Bytes of a file, or of a folder with everything inside; 0 if it isn't there.
fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path).map_or(0, |entries| entries.filter_map(|e| e.ok()).map(|e| size(&e.path())).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn removing_notes_runtime_respects_active_sessions_and_keeps_notes() {
        let root = std::env::temp_dir().join(format!("lingora-remove-notes-{}", std::process::id()));
        let runtime = root.join("notes-asr");
        let dir = root.join("models");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&runtime).unwrap();
        std::fs::write(runtime.join("download.part"), b"fragment").unwrap();
        std::fs::write(root.join("note.json"), b"saved").unwrap();
        let settings = Settings::from_env_fallback();
        let active = crate::notes_install::ACCESS.try_read().unwrap();
        assert!(remove_in(&dir, "notes_asr", &settings).is_err());
        assert!(runtime.exists());
        drop(active);
        remove_in(&dir, "notes_asr", &settings).unwrap();
        assert!(!runtime.exists());
        assert_eq!(std::fs::read(root.join("note.json")).unwrap(), b"saved");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Cuts a download halfway and checks that the next one continues from there.
    #[tokio::test]
    #[ignore]
    async fn resumes_a_partial_download() {
        let url = "https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/master/README.md";
        let full = reqwest::get(url).await.unwrap().bytes().await.unwrap();
        let dest = std::env::temp_dir().join("lingora-resume-test.md");
        let _ = std::fs::remove_file(&dest);
        std::fs::write(partial(&dest), &full[..full.len() / 2]).unwrap();
        let first = std::sync::Mutex::new(None);
        fetch(url, &dest, &|have, total| {
            first.lock().unwrap().get_or_insert((have, total));
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), full.to_vec());
        assert_eq!(first.lock().unwrap().unwrap(), ((full.len() / 2) as u64, full.len() as u64));
    }

    /// Downloads the voice (~145 MB) into a temp folder and checks that it
    /// extracts the files the engine needs.
    #[tokio::test]
    #[ignore]
    async fn downloads_the_voice() {
        let dir = std::env::temp_dir().join("lingora-voice-test").join(crate::tts::MODEL_NAME);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let mut settings = Settings::from_env_fallback();
        settings.tts_model_dir = dir.clone();
        assert!(!Model::Voice.is_installed(&settings));
        download(Model::Voice, &settings, &|_, _| {}).await.unwrap();
        assert!(crate::tts::TtsEngine::is_installed(&dir));
    }

    /// Lists (without deleting anything) what is in the real models folder:
    /// `cargo test --lib models::tests::lists_the_real_folder -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lists_the_real_folder() {
        for item in on_disk(&Settings::from_env_fallback()) {
            eprintln!("{item:?}");
        }
    }

    /// In a temp models folder: the current models and their downloads are
    /// not leftovers; a replaced model and an unknown file are; hidden files
    /// are ignored. Deleting a model takes its half download too.
    #[test]
    fn finds_leftovers_and_removes_a_model() {
        let dir = std::env::temp_dir().join(format!("lingora-leftovers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("kokoro-multi-lang-v1_0")).unwrap();
        let mut settings = Settings::from_env_fallback();
        settings.translator_model = dir.join(crate::translator::MODEL_FILE);
        settings.tts_model_dir = dir.join(crate::tts::MODEL_NAME);
        std::fs::write(&settings.translator_model, b"model").unwrap();
        std::fs::write(partial(&Model::Voice.download_path(&settings)), b"half").unwrap();
        std::fs::write(dir.join("Hy-MT2-1.8B-Q4_K_M.gguf"), b"old").unwrap();
        std::fs::write(dir.join("kokoro-multi-lang-v1_0/model.onnx"), b"older").unwrap();
        std::fs::write(dir.join("something-else.bin"), b"?").unwrap();
        std::fs::write(dir.join(".DS_Store"), b"").unwrap();

        let names: Vec<String> = leftovers(&dir, &settings).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Hy-MT2-1.8B-Q4_K_M.gguf", "kokoro-multi-lang-v1_0", "something-else.bin"]);
        assert_eq!(previous("Hy-MT2-1.8B-Q4_K_M.gguf"), "translator");
        assert_eq!(previous("kokoro-multi-lang-v1_0"), "voice");
        assert_eq!(previous("something-else.bin"), "");
        assert_eq!(size(&dir.join("kokoro-multi-lang-v1_0")), 5);
        assert_eq!(Model::Voice.paths(&settings).iter().map(|p| size(p)).sum::<u64>(), 4);

        remove_in(&dir, Model::Voice.id(), &settings).unwrap();
        assert!(!partial(&Model::Voice.download_path(&settings)).exists());
        assert!(settings.translator_model.exists());
        remove_in(&dir, "kokoro-multi-lang-v1_0", &settings).unwrap();
        assert!(!dir.join("kokoro-multi-lang-v1_0").exists());
        // Only what is listed: nothing outside the folder, nor a current model by name.
        assert!(remove_in(&dir, "../etc", &settings).is_err());
        assert!(remove_in(&dir, crate::translator::MODEL_FILE, &settings).is_err());
        assert!(settings.translator_model.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
