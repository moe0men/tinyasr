# TinyASR worker for DeepSeek Harness

Windows x64 native worker for the DeepSeek Harness TinyASR speech-to-text
provider.

Assets:

- `tinyasr-worker-win32-x64.exe` — standalone executable with the static C
  runtime;
- `SHA256SUMS.txt` — SHA-256 of the executable;
- `LICENSE` — upstream TinyASR Apache-2.0 license;
- `NOTICE.md` — fork and dependency notices.

The executable was built by GitHub Actions from the tagged source commit using
Rust 1.100.1 and the command
`cargo build --release --locked -p tinyasr-worker`.

Protocol version 1 accepts complete 16 kHz mono PCM16 WAV recordings. It does
not stream partial transcripts yet.
