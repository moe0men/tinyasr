# tinyasr-worker

`tinyasr-worker` is a small, persistent native process that exposes the upstream
TinyASR Rust library to the DeepSeek Harness speech-to-text provider.

It loads one `.tzf` recognizer, its Silero VAD model, and an optional `tinypar`
model once. It then reads JSON-lines requests from stdin and writes JSON-lines
responses to stdout. Each transcription request contains a complete canonical
16 kHz mono PCM16 WAV recording and one language code. The worker uses the
upstream `Transcription` (full-context, finished-recording) API.

## Build

Requirements: Rust 1.100.1 or newer and the platform toolchain for the target.

```sh
cargo build --release --locked -p tinyasr-worker
```

On Windows x64 the release workflow enables the static C runtime:

```powershell
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked -p tinyasr-worker
```

The executable is `target/release/tinyasr-worker.exe` on Windows and
`target/release/tinyasr-worker` elsewhere.

## Run

```sh
tinyasr-worker --model en-ru-uk.tzf --vad silero_vad.onnx --para tinypar.tpar --threads 2
```

The process prints one readiness object on stdout:

```json
{"type":"ready","protocol":1,"workerVersion":"0.1.0","tinyasrVersion":10,"languages":["en","ru","uk"]}
```

See [PROTOCOL.md](PROTOCOL.md) for the request and response format. Diagnostics
are written to stderr only. The process is intended to be managed by the DSH
provider, which terminates and restarts it on failure or idle timeout.

## Releases

Pushing a `worker-v*` tag builds the Windows x64 executable in GitHub Actions
and publishes it as a GitHub Release. The workflow is
`.github/workflows/release-worker.yml`. Release assets are the raw executable,
the upstream Apache-2.0 license, this fork's notice, and `SHA256SUMS.txt`.

The current release is deliberately batch-only. The protocol is versioned so a
future streaming mode can add TinyASR `Session` events without changing the
provider's installation or download path.
