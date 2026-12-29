# Worker protocol, version 1

Transport: UTF-8 JSON, one object per line. Requests are written to stdin;
responses and diagnostics are read from stdout. Stderr is not part of the
protocol.

## Startup

The worker loads the model before printing any protocol line. On success it
prints exactly:

```json
{"type":"ready","protocol":1,"workerVersion":"0.1.0","tinyasrVersion":10,"languages":["en","ru","uk"]}
```

The language list is read from the loaded model. A model load failure is
written to stderr and exits nonzero without printing a readiness line.

## Transcription

Request:

```json
{
  "id": "request-1",
  "command": "transcribe",
  "language": "ru",
  "wav": "<base64 of canonical 16 kHz mono PCM16 WAV>",
  "beam": 4
}
```

`beam` is optional and defaults to the TinyASR default (4).

Success response:

```json
{
  "type": "result",
  "id": "request-1",
  "text": "Распознанный текст.",
  "audioSeconds": 2.5,
  "inferenceSeconds": 0.3
}
```

Failure response:

```json
{
  "type": "error",
  "id": "request-1",
  "code": "invalid-input",
  "message": "expected 16 kHz mono PCM16 WAV"
}
```

`code` is `invalid-input` for malformed requests, unsupported WAV input, or a
language the loaded model does not contain. `internal` is reserved for
non-input inference failures. Empty text is a valid transcript for silence.

Requests are processed serially. The DSH provider sends at most one request at
a time, cancels by terminating the process, and starts a fresh worker for the
next recording.

## Shutdown

```json
{"command":"shutdown"}
```

The worker exits successfully without a response.
