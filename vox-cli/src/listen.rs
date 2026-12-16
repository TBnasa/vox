use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::config::{Config, OutputMode};
use crate::jsonfmt;
use crate::util::{command_exists, now_f64, process_alive, send_signal, truthy};

fn object(fields: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in fields {
        map.insert(key.to_owned(), value);
    }
    Value::Object(map)
}

fn rounded(value: f64, digits: i32) -> Value {
    let factor = 10_f64.powi(digits);
    let rounded = (value * factor).round() / factor;
    serde_json::Number::from_f64(rounded).map_or(Value::Null, Value::Number)
}

fn hallucinations() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        HashSet::from([
            "thank you.",
            "thank you",
            "thanks for watching.",
            "thanks for watching",
            "subtitles by",
            "amara.org",
        ])
    })
}

fn pid_from_state(state: &Map<String, Value>) -> Option<i32> {
    match state.get("pid")? {
        Value::Number(number) => number.as_i64().and_then(|value| i32::try_from(value).ok()),
        Value::String(text) => text.trim().parse::<i32>().ok(),
        Value::Bool(flag) => Some(i32::from(*flag)),
        _ => None,
    }
}

fn read_listen_state(path: &Path) -> Option<Map<String, Value>> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text)
        .ok()?
        .as_object()
        .cloned()
}

fn remove_if_exists(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("warning: could not remove {}: {error}", path.display());
    }
}

fn write_listen_state(path: &Path, state: &Map<String, Value>) -> Result<(), String> {
    let encoded = jsonfmt::compact(&Value::Object(state.clone()))?;
    let mut handle = fs::File::create(path).map_err(|error| error.to_string())?;
    handle
        .write_all(encoded.as_bytes())
        .map_err(|error| error.to_string())
}

fn stop_recording(pid: i32, timeout: f64) {
    if !send_signal(pid, libc::SIGINT) {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs_f64(timeout);
    while Instant::now() < deadline {
        if !process_alive(pid) {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !send_signal(pid, libc::SIGKILL) {
        eprintln!("warning: could not send SIGKILL to {pid}");
    }
}

fn audio_rms(path: &Path) -> f64 {
    let Ok(bytes) = fs::read(path) else {
        return 0.0;
    };
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return 0.0;
    }
    let mut offset = 12_usize;
    let mut pcm_16 = false;
    let mut samples: Vec<i16> = Vec::new();
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]);
        let size_usize = usize::try_from(size).unwrap_or(bytes.len());
        let start = offset + 8;
        let end = start.saturating_add(size_usize).min(bytes.len());
        if chunk_id == b"fmt " && end.saturating_sub(start) >= 16 {
            let format_tag = u16::from_le_bytes([bytes[start], bytes[start + 1]]);
            let bits = u16::from_le_bytes([bytes[start + 14], bytes[start + 15]]);
            pcm_16 = format_tag == 1 && bits == 16;
        } else if chunk_id == b"data" {
            if pcm_16 {
                let mut cursor = start;
                while cursor + 2 <= end {
                    samples.push(i16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]));
                    cursor += 2;
                }
            }
            break;
        }
        let padded = size_usize.saturating_add(size_usize & 1);
        offset = start.saturating_add(padded);
    }
    if !pcm_16 || samples.is_empty() {
        return 0.0;
    }
    let mut total = 0.0_f64;
    for sample in &samples {
        let value = f64::from(*sample);
        total += value * value;
    }
    let count = f64::from(u32::try_from(samples.len()).unwrap_or(u32::MAX));
    (total / count).sqrt()
}

pub fn clean_transcript(text: &str) -> String {
    let mut cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned = cleaned.trim().to_owned();
    if cleaned.starts_with('"')
        && cleaned.ends_with('"')
        && cleaned.chars().count() > 1
        && cleaned.len() > 1
    {
        cleaned = cleaned[1..cleaned.len() - 1].trim().to_owned();
    }
    cleaned
}

fn whisper_run(config: &Config, wav: &str, prefix: &Path) -> Result<String, String> {
    let mut child = Command::new(&config.stt_bin)
        .arg("-m")
        .arg(&config.stt_model)
        .arg("-f")
        .arg(wav)
        .arg("-l")
        .arg(&config.stt_lang)
        .args(["-nt", "-np", "-otxt", "-of"])
        .arg(prefix)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("whisper failed: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    if let Err(error) = child.kill() {
                        eprintln!("warning: whisper kill failed: {error}");
                    }
                    if let Err(error) = child.wait() {
                        eprintln!("warning: whisper wait failed: {error}");
                    }
                    return Err("whisper failed: command timed out after 120 seconds".to_owned());
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(format!("whisper failed: {error}")),
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("whisper failed: {error}"))?;
    let mut text = String::new();
    let transcript_path = format!("{}.txt", prefix.display());
    if let Ok(contents) = fs::read_to_string(&transcript_path) {
        text = contents.trim().to_owned();
    }
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    }
    Ok(clean_transcript(&text))
}

fn emit(result: &Value, return_code: i32, output_mode: OutputMode) -> i32 {
    if output_mode == OutputMode::Json {
        if let Ok(encoded) = jsonfmt::compact(result) {
            println!("{encoded}");
        }
    } else if result.get("error").is_some_and(truthy) {
        let error = result
            .get("error")
            .map_or_else(String::new, jsonfmt::py_str);
        eprintln!("error: {error}");
    } else if result.get("text").is_some_and(truthy) {
        let text = result.get("text").map_or_else(String::new, jsonfmt::py_str);
        println!("{text}");
    } else if let Some(message) = result.get("message") {
        println!("{}", jsonfmt::py_str(message));
    } else {
        println!("done");
    }
    return_code
}

pub fn listen(config: &Config, command: &str, output_mode: OutputMode) -> i32 {
    if command == "start" {
        if let Some(state) = read_listen_state(&config.stt_runtime)
            && let Some(pid) = pid_from_state(&state)
            && process_alive(pid)
        {
            let result = object(vec![
                ("ok", Value::Bool(true)),
                ("status", Value::String("recording".to_owned())),
                ("pid", Value::from(pid)),
                (
                    "message",
                    Value::String("recording already running".to_owned()),
                ),
            ]);
            return emit(&result, 0, output_mode);
        }
        if !command_exists("pw-record") {
            let result = object(vec![
                ("ok", Value::Bool(false)),
                ("error", Value::String("pw-record not found".to_owned())),
            ]);
            return emit(&result, 1, output_mode);
        }
        if let Err(error) = fs::create_dir_all(&config.stt_cache) {
            eprintln!("warning: could not create cache directory: {error}");
        }
        let wav = config.stt_cache.join("recording.wav");
        remove_if_exists(&wav);
        remove_if_exists(&config.stt_cache.join("transcript.txt"));
        let log_path = config.stt_cache.join("recording.log");
        let log = match fs::File::create(&log_path) {
            Ok(file) => file,
            Err(error) => {
                let result = object(vec![
                    ("ok", Value::Bool(false)),
                    (
                        "error",
                        Value::String(format!("recording did not start: {error}")),
                    ),
                ]);
                return emit(&result, 1, output_mode);
            }
        };
        let log_for_err = match log.try_clone() {
            Ok(file) => file,
            Err(error) => {
                let result = object(vec![
                    ("ok", Value::Bool(false)),
                    (
                        "error",
                        Value::String(format!("recording did not start: {error}")),
                    ),
                ]);
                return emit(&result, 1, output_mode);
            }
        };
        let mut command_record = Command::new("pw-record");
        if !config.stt_source.is_empty() {
            command_record.arg("--target").arg(&config.stt_source);
        }
        command_record
            .args(["--rate", "16000", "--channels", "1", "--format", "s16"])
            .arg(&wav)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_for_err));
        command_record.process_group(0);
        let mut child = match command_record.spawn() {
            Ok(child) => child,
            Err(error) => {
                let result = object(vec![
                    ("ok", Value::Bool(false)),
                    (
                        "error",
                        Value::String(format!("recording did not start: {error}")),
                    ),
                ]);
                return emit(&result, 1, output_mode);
            }
        };
        thread::sleep(Duration::from_millis(350));
        if child.try_wait().ok().flatten().is_some() {
            let error_text = fs::read_to_string(&log_path)
                .map(|text| {
                    let chars: Vec<char> = text.chars().collect();
                    let start = chars.len().saturating_sub(200);
                    chars[start..].iter().collect::<String>().trim().to_owned()
                })
                .unwrap_or_default();
            let result = object(vec![
                ("ok", Value::Bool(false)),
                (
                    "error",
                    Value::String(format!("pw-record exited: {error_text}")),
                ),
            ]);
            return emit(&result, 1, output_mode);
        }
        let pid = i32::try_from(child.id()).unwrap_or(0);
        let mut state = Map::new();
        state.insert("pid".to_owned(), Value::from(pid));
        state.insert(
            "wav".to_owned(),
            Value::String(wav.to_string_lossy().into_owned()),
        );
        state.insert(
            "started".to_owned(),
            serde_json::Number::from_f64(now_f64()).map_or(Value::Null, Value::Number),
        );
        if let Err(error) = write_listen_state(&config.stt_runtime, &state) {
            eprintln!("warning: could not save listen state: {error}");
        }
        let result = object(vec![
            ("ok", Value::Bool(true)),
            ("status", Value::String("recording".to_owned())),
            ("pid", Value::from(pid)),
            ("wav", Value::String(wav.to_string_lossy().into_owned())),
            ("message", Value::String("listening".to_owned())),
        ]);
        return emit(&result, 0, output_mode);
    }

    if command == "cancel" {
        let state = read_listen_state(&config.stt_runtime).unwrap_or_default();
        if let Some(pid) = pid_from_state(&state)
            && process_alive(pid)
        {
            stop_recording(pid, 2.5);
        }
        remove_if_exists(&config.stt_runtime);
        remove_if_exists(&config.stt_cache.join("recording.wav"));
        remove_if_exists(&config.stt_cache.join("transcript.txt"));
        let result = object(vec![
            ("ok", Value::Bool(true)),
            ("message", Value::String("cancelled".to_owned())),
        ]);
        return emit(&result, 0, output_mode);
    }

    if command == "status" {
        let state = read_listen_state(&config.stt_runtime);
        let recording = state
            .as_ref()
            .and_then(pid_from_state)
            .is_some_and(process_alive);
        let result = object(vec![
            ("ok", Value::Bool(true)),
            ("recording", Value::Bool(recording)),
            ("engine", Value::String("whisper.cpp".to_owned())),
        ]);
        return emit(&result, 0, output_mode);
    }

    if command != "stop" {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            (
                "error",
                Value::String("usage: vox listen start|stop|cancel|status".to_owned()),
            ),
        ]);
        return emit(&result, 2, output_mode);
    }

    let Some(state) = read_listen_state(&config.stt_runtime) else {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            ("error", Value::String("no active recording".to_owned())),
        ]);
        return emit(&result, 1, output_mode);
    };
    let wav = state.get("wav").filter(|value| truthy(value)).map_or_else(
        || config.stt_cache.join("recording.wav"),
        |value| PathBuf::from(jsonfmt::py_str(value)),
    );
    if let Some(pid) = pid_from_state(&state)
        && process_alive(pid)
    {
        stop_recording(pid, 2.5);
    }
    remove_if_exists(&config.stt_runtime);
    let now = now_f64();
    let started = state
        .get("started")
        .filter(|value| truthy(value))
        .and_then(|value| match value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })
        .unwrap_or(now);
    let duration = (now - started).max(0.0);
    let wav_ok = fs::metadata(&wav).is_ok_and(|metadata| metadata.len() >= 4000);
    if !wav_ok {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            ("error", Value::String("No speech detected".to_owned())),
        ]);
        return emit(&result, 4, output_mode);
    }
    let rms = audio_rms(&wav);
    if rms < config.stt_rms {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            ("error", Value::String("No speech detected".to_owned())),
            ("rms", rounded(rms, 1)),
        ]);
        return emit(&result, 4, output_mode);
    }
    if !config.stt_bin.exists() {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            (
                "error",
                Value::String(format!(
                    "whisper-cli not found: {} (run scripts/install-whisper.sh)",
                    config.stt_bin.display()
                )),
            ),
        ]);
        return emit(&result, 1, output_mode);
    }
    if !config.stt_model.exists() {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            (
                "error",
                Value::String(format!(
                    "whisper model not found: {} (run scripts/install-whisper.sh)",
                    config.stt_model.display()
                )),
            ),
        ]);
        return emit(&result, 1, output_mode);
    }
    let prefix = config.stt_cache.join("transcript");
    let text = match whisper_run(config, &wav.to_string_lossy(), &prefix) {
        Ok(text) => text,
        Err(error) => {
            let result = object(vec![
                ("ok", Value::Bool(false)),
                ("error", Value::String(error)),
            ]);
            return emit(&result, 1, output_mode);
        }
    };
    let lowered = text.to_lowercase();
    let normalized = lowered.trim_matches(|character| matches!(character, ' ' | '.' | '!' | '?'));
    if text.is_empty() || hallucinations().contains(normalized) {
        let result = object(vec![
            ("ok", Value::Bool(false)),
            ("error", Value::String("No speech detected".to_owned())),
            ("rms", rounded(rms, 1)),
        ]);
        return emit(&result, 4, output_mode);
    }
    let result = object(vec![
        ("ok", Value::Bool(true)),
        ("text", Value::String(text)),
        ("engine", Value::String("whisper.cpp".to_owned())),
        ("duration", rounded(duration, 2)),
        ("rms", rounded(rms, 1)),
    ]);
    emit(&result, 0, output_mode)
}

pub fn open_dock(config: &Config) -> i32 {
    let pid_path = config.runtime_dir.join("vox-dock.pid");
    if let Ok(text) = fs::read_to_string(&pid_path)
        && let Ok(pid) = text.trim().parse::<i32>()
        && process_alive(pid)
        && send_signal(pid, libc::SIGUSR1)
    {
        return 0;
    }
    remove_if_exists(&pid_path);
    let candidates = [
        config.app_dir.join("vox-dock"),
        config
            .app_dir
            .join("dock-rust")
            .join("target")
            .join("release")
            .join("vox-dock"),
    ];
    let Some(binary) = candidates.iter().find(|path| path.exists()) else {
        eprintln!("error: vox-dock not found; run ./install.sh or build with cargo");
        return 2;
    };
    let mut command = Command::new(binary);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.process_group(0);
    match command.spawn() {
        Ok(_) => 0,
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}
