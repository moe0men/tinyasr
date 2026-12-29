//! Persistent JSON-lines worker for the DeepSeek Harness TinyASR provider.
//!
//! The model is loaded once from disk. Each request carries one complete canonical
//! 16 kHz mono PCM16 WAV recording and one language code. The worker returns the
//! final transcript, audio duration, and inference duration. Protocol traffic is
//! UTF-8 JSON on stdin/stdout; diagnostics go only to stderr.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tinyasr::{Event, Models, Options as AsrOptions, Session, Transcription, Word};

const PROTOCOL_VERSION: u32 = 2;
const WORKER_VERSION: &str = env!("CARGO_PKG_VERSION");
const SAMPLE_RATE_HZ: usize = 16_000;

struct Options {
    model: PathBuf,
    vad: PathBuf,
    para: Option<PathBuf>,
    threads: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    id: Option<String>,
    command: String,
    language: Option<String>,
    wav: Option<String>,
    pcm16: Option<String>,
    beam: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ready<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    protocol: u32,
    worker_version: &'static str,
    tinyasr_version: u32,
    languages: &'a [String],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResultMessage {
    #[serde(rename = "type")]
    kind: &'static str,
    id: String,
    text: String,
    audio_seconds: f64,
    inference_seconds: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorMessage {
    #[serde(rename = "type")]
    kind: &'static str,
    id: Option<String>,
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
struct WordMessage {
    text: String,
    start: f32,
    end: f32,
    join: bool,
}

impl From<&Word> for WordMessage {
    fn from(word: &Word) -> Self {
        Self {
            text: word.text.clone(),
            start: word.start,
            end: word.end,
            join: word.join,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StreamEvent {
    Commit {
        words: Vec<WordMessage>,
    },
    Replace {
        words: Vec<WordMessage>,
    },
    Partial {
        open: Vec<WordMessage>,
        tail: Vec<WordMessage>,
    },
    Eou {
        at: f32,
        p: f32,
    },
}

fn words_message(words: &[Word]) -> Vec<WordMessage> {
    words.iter().map(WordMessage::from).collect()
}

fn events_message(events: Vec<Event>) -> Vec<StreamEvent> {
    events
        .into_iter()
        .map(|event| match event {
            Event::Commit(words) => StreamEvent::Commit {
                words: words_message(&words),
            },
            Event::Replace(words) => StreamEvent::Replace {
                words: words_message(&words),
            },
            Event::Partial { open, tail } => StreamEvent::Partial {
                open: words_message(&open),
                tail: words_message(&tail),
            },
            Event::Eou { at, p } => StreamEvent::Eou { at, p },
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EventsMessage {
    #[serde(rename = "type")]
    kind: &'static str,
    id: String,
    events: Vec<StreamEvent>,
}

enum WorkerError {
    InvalidInput(String),
    Internal(String),
}

impl WorkerError {
    fn parts(self) -> (String, &'static str) {
        match self {
            WorkerError::InvalidInput(message) => (message, "invalid-input"),
            WorkerError::Internal(message) => (message, "internal"),
        }
    }
}

fn usage() -> &'static str {
    "tinyasr-worker --model <model.tzf> --vad <silero_vad.onnx> [--para <tinypar.tpar>] [--threads <n>]\n\
     \n\
     Reads UTF-8 JSON requests from stdin and writes JSON responses to stdout.\n\
     Protocol version 2 supports transcribe, stream_start, stream_push, stream_finish, stream_cancel and shutdown commands."
}

fn parse_args() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let mut model = None;
    let mut vad = None;
    let mut para = None;
    let mut threads = 1usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            "--model" => {
                model = Some(PathBuf::from(args.next().ok_or("--model needs a path")?));
            }
            "--vad" => {
                vad = Some(PathBuf::from(args.next().ok_or("--vad needs a path")?));
            }
            "--para" => {
                para = Some(PathBuf::from(args.next().ok_or("--para needs a path")?));
            }
            "--threads" => {
                let value = args.next().ok_or("--threads needs a number")?;
                threads = value
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --threads value: {value}"))?;
                if threads == 0 || threads > 64 {
                    return Err("--threads must be between 1 and 64".into());
                }
            }
            other => return Err(format!("unknown argument: {other}\n\n{}", usage())),
        }
    }
    Ok(Options {
        model: model.ok_or("missing --model")?,
        vad: vad.ok_or("missing --vad")?,
        para,
        threads,
    })
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn decode_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("expected a RIFF/WAVE recording".into());
    }
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<(usize, usize)> = None;
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let chunk = &bytes[offset..offset + 4];
        let size = u32_at(bytes, offset + 4) as usize;
        let body = offset + 8;
        let end = body.checked_add(size).ok_or("WAV chunk size overflow")?;
        if end > bytes.len() {
            return Err("truncated WAV chunk".into());
        }
        if chunk == b"fmt " {
            if size < 16 {
                return Err("WAV fmt chunk is too short".into());
            }
            format = Some((
                u16_at(bytes, body),
                u16_at(bytes, body + 2),
                u32_at(bytes, body + 4),
                u16_at(bytes, body + 14),
            ));
        } else if chunk == b"data" {
            data = Some((body, size));
        }
        offset = end + (size & 1);
    }
    let (format_tag, channels, sample_rate, bits) = format.ok_or("WAV has no fmt chunk")?;
    if format_tag != 1 || channels != 1 || sample_rate as usize != SAMPLE_RATE_HZ || bits != 16 {
        return Err(format!(
            "expected 16 kHz mono PCM16 WAV, received {} Hz, {} channel(s), {}-bit format {}",
            sample_rate, channels, bits, format_tag
        ));
    }
    let (start, size) = data.ok_or("WAV has no data chunk")?;
    if size == 0 || size % 2 != 0 {
        return Err("WAV data is empty or not 16-bit aligned".into());
    }
    let mut pcm = Vec::with_capacity(size / 2);
    for sample in bytes[start..start + size].chunks_exact(2) {
        pcm.push(f32::from(i16::from_le_bytes([sample[0], sample[1]])) / 32768.0);
    }
    Ok(pcm)
}

fn decode_pcm16(encoded: &str) -> Result<Vec<f32>, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("invalid base64 audio: {error}"))?;
    if bytes.is_empty() || bytes.len() % 2 != 0 {
        return Err("stream audio must be non-empty 16-bit PCM".into());
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|chunk| f32::from(i16::from_le_bytes([chunk[0], chunk[1]])) / 32768.0)
        .collect())
}

fn request_id(request: &Request) -> Result<String, WorkerError> {
    request
        .id
        .clone()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("request requires a non-empty id".into()))
}

fn transcribe_language(request: &Request) -> Result<&str, WorkerError> {
    request
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("request requires a language".into()))
}

fn stream_start<'a>(
    models: &'a Models,
    request: &Request,
    stream: &mut Option<Session<'a>>,
) -> Result<Vec<StreamEvent>, WorkerError> {
    if stream.is_some() {
        return Err(WorkerError::InvalidInput(
            "a streaming session is already active".into(),
        ));
    }
    let language = transcribe_language(request)?;
    let beam = request.beam.unwrap_or(tinyasr::DEFAULT_BEAM).clamp(1, 16);
    let session = Session::new(
        models,
        language,
        AsrOptions {
            beam,
            ..Default::default()
        },
    )
    .map_err(WorkerError::InvalidInput)?;
    *stream = Some(session);
    Ok(Vec::new())
}

fn stream_push(
    request: &Request,
    stream: &mut Option<Session<'_>>,
) -> Result<Vec<StreamEvent>, WorkerError> {
    let encoded = request
        .pcm16
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("stream_push requires pcm16 audio".into()))?;
    let pcm = decode_pcm16(encoded).map_err(WorkerError::InvalidInput)?;
    let session = stream
        .as_mut()
        .ok_or_else(|| WorkerError::InvalidInput("no active streaming session".into()))?;
    Ok(events_message(session.push(&pcm)))
}

fn stream_finish(stream: &mut Option<Session<'_>>) -> Result<Vec<StreamEvent>, WorkerError> {
    let mut session = stream
        .take()
        .ok_or_else(|| WorkerError::InvalidInput("no active streaming session".into()))?;
    Ok(events_message(session.finish()))
}

fn transcribe(models: &Models, request: &Request) -> Result<ResultMessage, WorkerError> {
    let id = request
        .id
        .clone()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("transcribe requires a non-empty id".into()))?;
    let language = request
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("transcribe requires a language".into()))?;
    let encoded = request
        .wav
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WorkerError::InvalidInput("transcribe requires wav audio".into()))?;
    let wav = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| WorkerError::InvalidInput(format!("invalid base64 audio: {error}")))?;
    let pcm = decode_wav(&wav).map_err(WorkerError::InvalidInput)?;
    let beam = request.beam.unwrap_or(tinyasr::DEFAULT_BEAM).clamp(1, 16);

    let started = Instant::now();
    let mut transcription = Transcription::new(models, language, beam).map_err(|error| {
        let message = format!("cannot start transcription: {error}");
        if error.contains("language") {
            WorkerError::InvalidInput(message)
        } else {
            WorkerError::Internal(message)
        }
    })?;
    transcription.push(&pcm);
    transcription.finish();
    let mut text = String::new();
    for words in transcription.by_ref() {
        for word in words {
            if word.text.is_empty() {
                continue;
            }
            if !text.is_empty() && !word.join {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
    }
    let inference_seconds = started.elapsed().as_secs_f64();
    Ok(ResultMessage {
        kind: "result",
        id,
        text: text.trim().to_owned(),
        audio_seconds: pcm.len() as f64 / SAMPLE_RATE_HZ as f64,
        inference_seconds,
    })
}

fn emit<T: Serialize>(out: &mut impl Write, message: &T) -> Result<(), String> {
    serde_json::to_writer(&mut *out, message)
        .map_err(|error| format!("cannot encode worker response: {error}"))?;
    out.write_all(b"\n")
        .and_then(|()| out.flush())
        .map_err(|error| format!("cannot write worker response: {error}"))
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
    let mut models = Models::load_file(&options.model, &options.vad)
        .map_err(|error| format!("failed to load TinyASR models: {error}"))?;
    if let Some(para) = options.para.as_deref() {
        models
            .set_para_file(Some(para))
            .map_err(|error| format!("failed to load tinypar: {error}"))?;
    }
    models.set_threads(options.threads);
    let languages: Vec<String> = models.langs().into_iter().map(str::to_owned).collect();

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    emit(
        &mut out,
        &Ready {
            kind: "ready",
            protocol: PROTOCOL_VERSION,
            worker_version: WORKER_VERSION,
            tinyasr_version: tinyasr::version(),
            languages: &languages,
        },
    )?;

    let mut stream: Option<Session<'_>> = None;
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("cannot read request: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                emit(
                    &mut out,
                    &ErrorMessage {
                        kind: "error",
                        id: None,
                        code: "invalid-input",
                        message: format!("invalid request JSON: {error}"),
                    },
                )?;
                continue;
            }
        };
        let id = request.id.clone();
        match request.command.as_str() {
            "shutdown" => break,
            "transcribe" => match transcribe(&models, &request) {
                Ok(result) => emit(&mut out, &result)?,
                Err(error) => {
                    let (message, code) = error.parts();
                    emit(
                        &mut out,
                        &ErrorMessage {
                            kind: "error",
                            id,
                            code,
                            message,
                        },
                    )?;
                }
            },
            "stream_start" | "stream_push" | "stream_finish" | "stream_cancel" => {
                let id = match request_id(&request) {
                    Ok(id) => id,
                    Err(error) => {
                        let (message, code) = error.parts();
                        emit(
                            &mut out,
                            &ErrorMessage {
                                kind: "error",
                                id: request.id.clone(),
                                code,
                                message,
                            },
                        )?;
                        continue;
                    }
                };
                let result = match request.command.as_str() {
                    "stream_start" => stream_start(&models, &request, &mut stream),
                    "stream_push" => stream_push(&request, &mut stream),
                    "stream_finish" => stream_finish(&mut stream),
                    "stream_cancel" => {
                        stream = None;
                        Ok(Vec::new())
                    }
                    _ => unreachable!(),
                };
                match result {
                    Ok(events) => emit(
                        &mut out,
                        &EventsMessage {
                            kind: "events",
                            id,
                            events,
                        },
                    )?,
                    Err(error) => {
                        let (message, code) = error.parts();
                        emit(
                            &mut out,
                            &ErrorMessage {
                                kind: "error",
                                id: Some(id),
                                code,
                                message,
                            },
                        )?;
                    }
                }
            }
            other => emit(
                &mut out,
                &ErrorMessage {
                    kind: "error",
                    id,
                    code: "invalid-input",
                    message: format!("unknown command: {other}"),
                },
            )?,
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("tinyasr-worker: {error}");
        std::process::exit(1);
    }
}
