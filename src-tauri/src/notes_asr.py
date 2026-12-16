"""Private offline worker. Stdin carries length-prefixed 16 kHz float32 mono.
Only framed word lists go to stdout. No files, transcripts or audio in logs.
"""
import json
import math
from pathlib import Path
import struct
import sys

import mlx.core as mx
import numpy as np
from mlx_audio.stt.utils import load_model

RATE = 16000
MAX_BYTES = 4 * RATE * 12


def transcribe(model, raw):
    samples = np.frombuffer(raw, dtype="<f4")
    if not np.isfinite(samples).all():
        raise ValueError("Invalid audio")
    if np.max(np.abs(samples)) < 1e-5:
        return []
    duration = len(samples) / RATE
    result = model.generate(samples, language="auto", transcript_mode="verbatim",
                            word_timestamps=True, sample_rate=RATE, max_tokens=160)
    text = result.text.strip()
    if not text:
        return []
    # Do not drop words the aligner could not time. The VAD can still
    # commit the entire transcript at a pause without splitting inside it.
    whole = [{"text": text, "start": 0, "end": duration}]
    if result.unaligned_words or result.alignment_error:
        return whole
    words = []
    for segment in result.segments:
        for item in segment.get("words") or []:
            start, end = float(item["start"]), float(item["end"])
            if not (math.isfinite(start) and math.isfinite(end) and 0 <= start <= end):
                return whole
            if words and start < words[-1]["start"]:
                return whole
            words.append({"text": item["text"].strip(), "start": min(start, duration),
                          "end": min(end, duration)})
    if "".join(w["text"] for w in words) != "".join(text.split()):
        return whole
    return words


def send(data):
    payload = json.dumps(data, ensure_ascii=False, allow_nan=False).encode()
    sys.stdout.buffer.write(struct.pack("<I", len(payload)) + payload)
    sys.stdout.buffer.flush()


def main():
    mx.set_cache_limit(256 * 1024**2)
    model = load_model(Path(sys.argv[1]), strict=True)
    mx.eval(model.parameters())
    send("ready")
    while header := sys.stdin.buffer.read(4):
        size, = struct.unpack("<I", header)
        if size == 0 or size > MAX_BYTES or size % 4:
            raise ValueError("Invalid frame")
        raw = sys.stdin.buffer.read(size)
        if len(raw) != size:
            return
        send(transcribe(model, raw))


if __name__ == "__main__":
    main()
