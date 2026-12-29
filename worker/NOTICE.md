# Worker notices

`tinyasr-worker` is an addition in the `moe0men/tinyasr` fork. It uses the
upstream TinyASR library at
<https://github.com/dkaraush/tinyasr>, licensed under Apache-2.0. The upstream
license is included beside this notice as `LICENSE`.

The executable links the following Rust crates. Versions are pinned by the
workspace `Cargo.lock`.

| Crate | Version | License |
| --- | --- | --- |
| base64 | 0.22.1 | MIT OR Apache-2.0 |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| memchr | 2.8.3 | Unlicense OR MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_core | 1.0.229 | MIT OR Apache-2.0 |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.154 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| zmij | 1.0.23 | MIT |

Provenance and license texts for those crates are available from
<https://crates.io>. The worker is built with the static C runtime for Windows
x64 so that no separately installed Microsoft Visual C++ runtime is required.

The model files are distributed separately and have their own notice in
[MODELS_NOTICE.md](MODELS_NOTICE.md).
