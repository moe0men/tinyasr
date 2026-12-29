# TinyASR model asset notices

The `models-v1` release redistributes unmodified, gzip-compressed model assets
from upstream `dkaraush/tinyasr` commit
`c2e03f26442ab2e4b9e14c3919a85eede2f86d84`:

- `en-ru-uk.tzf.gz` — TinyASR recognizer weights for English, Russian, and
  Ukrainian;
- `silero_vad.onnx.gz` — Silero VAD model;
- `tinypar.tpar.gz` — optional TinyASR paragraph model.

Upstream TinyASR, including its model files, is licensed under the Apache
License 2.0. See the included `LICENSE` and
<https://github.com/dkaraush/tinyasr>.

The upstream README states that the models were trained primarily on YODAS v3
(ESPnet), available under CC BY 3.0:
<https://huggingface.co/datasets/espnet/yodas3>. Voice activity detection uses
Silero VAD, licensed under MIT: <https://github.com/snakers4/silero-vad>.

The recognizer, VAD, and paragraph files are decompressed by the DeepSeek
Harness provider before loading. The provider verifies pinned SHA-256 hashes of
both the release archives and the decompressed files.
