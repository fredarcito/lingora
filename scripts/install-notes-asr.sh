#!/bin/bash
# Provision the standalone local notes worker on an Apple Silicon Mac.
set -euo pipefail
umask 077
[[ "$(uname -s)" = Darwin && "$(uname -m)" = arm64 ]] || { echo "Apple Silicon required" >&2; exit 1; }
assets="$(cd "$(dirname "$0")/notes-asr" && pwd)"
root="$HOME/Library/Application Support/lingora/notes-asr"
revision=062c60e1cbad7fdb2591235b569fb8ba6b709f8b
base="https://huggingface.co/mlx-community/cohere-transcribe-2.0-8bit/resolve/$revision"
mkdir -p "$root/model/alignment_tokenizer"
cd "$root/model"
while read -r checksum file; do
  if [[ -f "$file" ]] && printf '%s  %s\n' "$checksum" "$file" | shasum -a 256 --check --status; then continue; fi
  curl --fail --location --retry 3 --proto '=https' "$base/$file" -o "$file.part"
  printf '%s  %s\n' "$checksum" "$file.part" | shasum -a 256 --check
  mv "$file.part" "$file"
done < "$assets/model.sha256"
if [[ ! -x "$root/venv/bin/python" ]]; then
  command -v uv >/dev/null || { echo "Install uv to provision the local Python runtime" >&2; exit 1; }
  export UV_PYTHON_INSTALL_DIR="$root/runtime"
  uv venv --managed-python --python 3.12.16 "$root/venv"
fi
if ! "$root/venv/bin/python" -I -B -c 'from mlx_audio.stt.models.cohere_asr_v2 import Model; import importlib.metadata as md; assert md.version("mlx-audio")=="0.6.12"' 2>/dev/null; then
  uv pip install --no-deps --only-binary :all: --require-hashes --python "$root/venv/bin/python" -r "$assets/requirements.txt"
fi
HF_HUB_OFFLINE=1 HF_HUB_DISABLE_TELEMETRY=1 "$root/venv/bin/python" -I -B -c 'import mlx.core as mx; from mlx_audio.stt.utils import load_model; print("Notes runtime ready:", mx.default_device())'
