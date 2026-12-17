//! Private, per-user Apple Silicon notes installation. No system Python,
//! shell, package manager or credentials are required at runtime.
use crate::{
    error::{Error, Result},
    models, notes_asr,
};
use ring::digest::{Context, SHA256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{fs, process::Command, sync::RwLock, time::timeout};

pub const ID: &str = "notes_asr";
pub const BYTES: u64 = 2_760_000_000;
const WEIGHTS: u64 = 2_567_665_059;
const FILES: &str = include_str!("../../scripts/notes-asr/model.sha256");
const REQUIREMENTS: &str = include_str!("../../scripts/notes-asr/requirements.txt");
const BASE: &str =
    "https://huggingface.co/mlx-community/cohere-transcribe-2.0-8bit/resolve/062c60e1cbad7fdb2591235b569fb8ba6b709f8b";
const UV: &str = "https://files.pythonhosted.org/packages/df/23/922ee60ec482d06335111c9ec0818f538cc3c8ceccebd9e810a804c9443d/uv-0.13.16-py3-none-macosx_11_0_arm64.whl";
const UV_SHA: &str = "12c4a629186e0bea6695a0f963e1ca37c151d904f51294e57382ee7adf52f208";
type Progress<'a> = dyn Fn(u64, u64, &'static str) + Send + Sync + 'a;

pub static ACCESS: RwLock<()> = RwLock::const_new(());
pub fn exclusive() -> Result<tokio::sync::RwLockWriteGuard<'static, ()>> {
    ACCESS.try_write().map_err(|_| fail("busy"))
}

fn fail(code: &str) -> Error {
    Error::Download(format!("notes_asr.{code}"))
}

pub fn root() -> PathBuf {
    crate::config::models_dir().with_file_name("notes-asr")
}

fn files() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES
        .lines()
        .map(|line| line.split_once("  ").expect("invalid embedded model manifest"))
}

/// Avoid hashing gigabytes at every launch. Also recognize the existing
/// developer installation, which has no completion marker.
pub fn installed(root: &Path) -> bool {
    !root.join(".installing").exists()
        && root.join("venv/bin/python").is_file()
        && root
            .join("venv/lib/python3.12/site-packages/mlx_audio/stt/models/cohere_asr_v2/__init__.py")
            .is_file()
        && root
            .join("venv/lib/python3.12/site-packages/mlx/core.cpython-312-darwin.so")
            .is_file()
        && files().all(|(_, name)| {
            root.join("model").join(name).metadata().is_ok_and(|m| {
                m.is_file()
                    && if name == "model.safetensors" {
                        m.len() == WEIGHTS
                    } else {
                        m.len() > 0
                    }
            })
        })
}

async fn valid(path: &Path, expected: &'static str) -> bool {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> std::io::Result<bool> {
        let mut file = std::fs::File::open(path)?;
        let mut hash = Context::new(&SHA256);
        let mut buf = vec![0; 1024 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        let actual: String = hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Ok(actual == expected)
    })
    .await
    .is_ok_and(|result| result.unwrap_or(false))
}

async fn verified(
    url: &str,
    dest: &Path,
    sha: &'static str,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<()> {
    if valid(dest, sha).await {
        return Ok(());
    }
    let staged = dest.with_file_name(format!("{}.download", dest.file_name().unwrap().to_string_lossy()));
    models::fetch(url, &staged, progress)
        .await
        .map_err(|_| fail("download"))?;
    if !valid(&staged, sha).await {
        let _ = fs::remove_file(staged).await;
        return Err(fail("checksum"));
    }
    fs::rename(staged, dest).await?;
    Ok(())
}

async fn run(root: &Path, exe: &Path, args: &[&str]) -> Result<()> {
    let child = Command::new(exe)
        .current_dir(root)
        .env_clear()
        .env("HOME", root)
        .env("PATH", "/usr/bin:/bin")
        .env("UV_PYTHON_INSTALL_DIR", root.join("runtime"))
        .env("UV_CACHE_DIR", root.join("cache"))
        .env("UV_LINK_MODE", "copy")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    if matches!(timeout(Duration::from_secs(900), child).await, Ok(Ok(status)) if status.success()) {
        Ok(())
    } else {
        Err(fail("runtime"))
    }
}

async fn runtime(root: &Path) -> Result<()> {
    let wheel = root.join("uv.whl");
    verified(UV, &wheel, UV_SHA, &|_, _| {}).await?;
    // Extract just the launcher from the checksum-verified wheel.
    run(root, Path::new("/usr/bin/unzip"), &["-jo", "uv.whl", "*/scripts/uv"]).await?;
    let uv = root.join("uv");
    fs::write(root.join("requirements.txt"), REQUIREMENTS).await?;
    run(
        root,
        &uv,
        &[
            "--no-config",
            "venv",
            "--clear",
            "--relocatable",
            "--managed-python",
            "--python",
            "3.12.16",
            "venv.next",
        ],
    )
    .await?;
    run(
        root,
        &uv,
        &[
            "--no-config",
            "pip",
            "install",
            "--python",
            "venv.next/bin/python",
            "--no-deps",
            "--only-binary",
            ":all:",
            "--require-hashes",
            "-r",
            "requirements.txt",
        ],
    )
    .await?;
    Ok(())
}

pub async fn install(root: &Path, progress: &Progress<'_>) -> Result<()> {
    if !notes_asr::ENABLED {
        return Err(fail("unsupported"));
    }
    let _guard = exclusive()?;
    let model = root.join("model");
    fs::create_dir_all(&model).await?;
    let marker = root.join(".installing");
    if !installed(root) {
        fs::write(&marker, b"").await?;
    }
    let mut done = 0;
    for (sha, name) in files() {
        let dest = model.join(name);
        progress(done, BYTES, "verify");
        verified(&format!("{BASE}/{name}"), &dest, sha, &|have, _| {
            progress((done + have).min(BYTES - 1), BYTES, "download")
        })
        .await?;
        done += fs::metadata(dest).await?.len();
    }
    progress(done, BYTES, "verify");
    if !notes_asr::probe(root, "venv").await {
        progress(done, BYTES, "runtime");
        runtime(root).await?;
        progress(BYTES - 1, BYTES, "verify");
        if !notes_asr::probe(root, "venv.next").await {
            return Err(fail("probe"));
        }
        // Swap only after validating the new environment against the real model.
        let current = root.join("venv");
        let backup = root.join("venv.previous");
        if current.exists() {
            if backup.exists() {
                fs::remove_dir_all(&backup).await?;
            }
            fs::rename(&current, &backup).await?;
        }
        if let Err(e) = fs::rename(root.join("venv.next"), &current).await {
            let _ = fs::rename(&backup, &current).await;
            return Err(e.into());
        }
        if !notes_asr::probe(root, "venv").await {
            let _ = fs::rename(&current, root.join("venv.next")).await;
            let _ = fs::rename(&backup, &current).await;
            return Err(fail("probe"));
        }
        let _ = fs::remove_dir_all(backup).await;
    }
    let _ = fs::remove_dir_all(root.join("cache")).await;
    for name in ["uv", "uv.whl", "requirements.txt"] {
        let _ = fs::remove_file(root.join(name)).await;
    }
    if marker.exists() {
        fs::remove_file(marker).await?;
    }
    if !installed(root) {
        return Err(fail("probe"));
    }
    progress(BYTES, BYTES, "ready");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_only_on_apple_silicon() {
        assert_eq!(models::Model::from_id(ID).is_some(), notes_asr::ENABLED);
        assert!(!models::Model::NotesAsr.required());
        assert_eq!(files().count(), 11);
        assert!(REQUIREMENTS
            .lines()
            .all(|line| line.contains("==") && line.contains("--hash=sha256:")));
    }

    #[tokio::test]
    async fn verify_before_reusing() {
        let path = std::env::temp_dir().join(format!("lingora-hash-{}", std::process::id()));
        fs::write(&path, b"abc").await.unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        verified("offline", &path, expected, &|_, _| panic!()).await.unwrap();
        fs::write(&path, b"bad").await.unwrap();
        assert!(!valid(&path, expected).await);
        fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "provisions a disposable Apple Silicon installation"]
    async fn provision() {
        let path = PathBuf::from(std::env::var_os("LINGORA_ASR_TEST_DIR").unwrap());
        assert!(path.is_absolute() && path.starts_with("/private/tmp") && path.ends_with("notes-asr-test"));
        let sent = std::sync::Mutex::new((0, ""));
        install(&path, &|done, total, stage| {
            let mut last = sent.lock().unwrap();
            assert!(done >= last.0 && done <= total);
            *last = (done, stage);
        })
        .await
        .unwrap();
        assert_eq!(*sent.lock().unwrap(), (BYTES, "ready"));
        assert!(installed(&path));
    }
}
