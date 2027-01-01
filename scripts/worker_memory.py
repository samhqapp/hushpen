"""Run from a checkout with Python 3 on Linux or 64-bit Windows.

python scripts/worker_memory.py path/to/hushpen-asr.exe path/to/models/whisper/*
python scripts/worker_memory.py path/to/hushpen-llm path/to/models/llm/*.gguf
python scripts/worker_memory.py path/to/hushpen-tts path/to/phonon --voice-engine phonon

Each argument is a model file, or a voice directory. Use the same WAV on both builds.
RSS includes the resident weights. Output contains hashes, never transcripts.
"""
import argparse
import ctypes as c
import glob
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import threading
import time
import wave


def linux_memory(process):
    total = 0
    files = {}
    for line in Path(f"/proc/{process.pid}/smaps").read_text().splitlines():
        if re.match(r"^[0-9a-f]+-", line):
            fields = line.split(maxsplit=5)
            name = fields[5] if len(fields) == 6 else ""
        elif line.startswith("Rss:"):
            size = int(line.split()[1]) * 1024
            total += size
            if name.startswith("/"):
                files[name] = files.get(name, 0) + size
    clients = {}
    for entry in Path(f"/proc/{process.pid}/fdinfo").iterdir():
        try:
            fields = dict(line.split(":", 1) for line in entry.read_text().splitlines() if ":" in line)
        except FileNotFoundError:
            continue
        if "drm-client-id" in fields:
            key = (fields.get("drm-pdev"), fields["drm-client-id"])
            clients[key] = sum(int(fields[field].split()[0]) * 1024
                               for field in ("drm-memory-vram", "drm-memory-gtt")
                               if fields.get(field, "").endswith(" KiB"))
    return total, files, sum(clients.values()) if clients else None


def windows_memory(process):
    # 64-bit MEMORY_BASIC_INFORMATION and PROCESS_MEMORY_COUNTERS.
    assert c.sizeof(c.c_void_p) == 8
    kernel = c.WinDLL("kernel32", use_last_error=True)
    handle = c.c_void_p(int(process._handle))
    counters = (c.c_uint64 * 10)()
    if not kernel.K32GetProcessMemoryInfo(handle, counters, c.sizeof(counters)):
        raise c.WinError(c.get_last_error())
    files = {}
    region = (c.c_uint64 * 6)()
    name = c.create_unicode_buffer(32768)
    address = 0
    while kernel.VirtualQueryEx(handle, c.c_void_p(address), region, c.sizeof(region)):
        base, _, _, size, state, kind = region
        address = base + size
        if kind & 0xffffffff != 0x40000 or state & 0xffffffff != 0x1000:
            continue  # MEM_MAPPED and MEM_COMMIT
        if not kernel.K32GetMappedFileNameW(handle, c.c_void_p(base), name, len(name)):
            continue
        for start in range(base, address, 4096 * 8192):
            pages = range(start, min(address, start + 4096 * 8192), 4096)
            entries = (c.c_uint64 * (2 * len(pages)))()
            entries[::2] = pages
            if not kernel.K32QueryWorkingSetEx(handle, entries, c.sizeof(entries)):
                raise c.WinError(c.get_last_error())
            resident = sum(flags & 1 for flags in entries[1::2]) * 4096
            files[name.value] = files.get(name.value, 0) + resident
    # WDDM reports process usage per adapter. A missing provider is not a zero.
    command = (
        "$ErrorActionPreference = 'Stop'; "
        "$rows = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory "
        f"-Filter \"Name LIKE 'pid_{process.pid}[_]%'\"; "
        "if ($rows) { ($rows | Measure-Object -Property TotalCommitted -Sum).Sum.ToString('F0') }"
    )
    try:
        gpu = int(subprocess.check_output(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
            timeout=10, stderr=subprocess.DEVNULL,
        ))
    except (OSError, subprocess.SubprocessError, ValueError):
        gpu = None
    return counters[2], files, gpu


def clip(source, folder, seconds):
    path = Path(folder) / f"{seconds}.wav"
    if not path.exists():
        with wave.open(str(source)) as src, wave.open(str(path), "wb") as out:
            assert (src.getframerate(), src.getnchannels(), src.getsampwidth()) == (16000, 1, 2)
            out.setparams(src.getparams())
            remaining = seconds * 16000
            while remaining:
                data = src.readframes(min(remaining, 16000))
                if not data:
                    if not src.tell():
                        raise ValueError("empty fixture")
                    src.rewind()
                remaining -= len(data) // 2
                out.writeframesraw(data)
    return str(path)


def check_audio(data):
    # Matching hashes can also mean that both runs returned the same NaNs.
    if not all(math.isfinite(x) for x, in struct.iter_unpack("<f", data)):
        raise ValueError("Non-finite audio. Check the voice weights for this processor.")


def run(args, worker, folder):
    def request(want, **message):
        body = json.dumps(message).encode()
        worker.stdin.write(struct.pack("<IB", len(body), 0) + body)
        worker.stdin.flush()
        digest = hashlib.sha256()
        while True:
            length, kind = struct.unpack("<IB", worker.stdout.read(5))
            if length > 16 * 1024 * 1024:
                raise ValueError("bad frame length")
            data = worker.stdout.read(length)
            if kind:
                if voice:
                    check_audio(data)
                digest.update(data)
                continue
            event = json.loads(data)
            if event["type"] == "error":
                raise RuntimeError(event)
            if event["type"] == want:
                digest.update(event.get("text", "").encode())
                return event, digest.hexdigest()

    def sample(label, model, elapsed=None, digest=None, audio_ms=None):
        time.sleep(0.25)  # the result frame precedes worker cleanup
        rss, files, gpu = (windows_memory if os.name == "nt" else linux_memory)(worker)
        mapped = {}
        for path in models:
            suffix = os.path.splitdrive(str(path))[1].casefold()
            mapped[path.name] = sum(value for name, value in files.items()
                                    if name.casefold().endswith(suffix)
                                    or suffix + os.sep in name.casefold())
        print(json.dumps(dict(model=model.name, step=label, rss=rss, mapped=mapped, gpu=gpu, audio_ms=audio_ms,
                              seconds=elapsed, sha256=digest)), flush=True)

    def load(model):
        fields = dict(threads=4, idle_secs=0)
        if voice:
            fields.update(dir=str(model), engine=voice)
        else:
            fields.update(path=str(model), gpu=ready.get("gpu", ready.get("backend") != "cpu"),
                          idle_action="unload")
        request("loaded", type="load_model", **fields)

    models = [Path(p).resolve() for item in args.models for p in glob.glob(item)
              if (Path(p).is_dir() if args.voice_engine else
                  Path(p).is_file() and p.endswith((".bin", ".gguf", ".tzf.gz", ".safetensors")))]
    if not models:
        raise ValueError("no matching model files or voice directories")
    voice = args.voice_engine
    cleanup = args.worker.stem.endswith("llm")
    ready, _ = request("ready", type="hello", protocol=2 if voice else 1)
    job = 0
    if args.switch_only and len(models) < 2:
        raise ValueError("switching requires at least two models")
    for model in models[:1] if args.switch_only else models:
        load(model)
        sample("loaded", model)
        if args.switch_only:
            break
        for index, seconds in enumerate([5, 60, 1800] + [15] * 10):
            job += 1
            if voice or cleanup:
                text = "Please put the blue notebook on the kitchen table. " * max(1, seconds // 4)
                if voice:
                    fields = dict(type="speak", text=text, speed=1.25, voice=None)
                else:
                    fields = dict(type="cleanup", user=text, system="Fix punctuation.", max_tokens=256)
            else:
                fields = dict(type="transcribe", wav_path=clip(args.wav, folder, seconds),
                              language=None, prompt=None)
            start = time.monotonic()
            event, digest = request("done" if voice else "result", job=job, **fields)
            sample(f"{seconds}s-{index}", model, time.monotonic() - start, digest, event.get("audio_ms"))
        time.sleep(60)
        sample("rest", model)
    if len(models) > 1:
        for i in range(10):
            model = models[(i + int(args.switch_only)) % len(models)]
            load(model)
            sample(f"switch-{i+1}", model)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    parser.add_argument("models", nargs="+")
    parser.add_argument("--voice-engine", choices=["neutts", "phonon", "kokoro"])
    parser.add_argument("--switch-only", action="store_true")
    parser.add_argument("--wav", default="crates/hushpen-engine/tests/fixtures/speech-short.wav")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder, subprocess.Popen(
        [str(args.worker.resolve())], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as worker:
        deadline = threading.Timer(3600 * len(args.models), worker.kill)
        deadline.start()
        try:
            run(args, worker, folder)
        finally:
            deadline.cancel()
            worker.kill()
            worker.wait()
