use std::fs::{self, OpenOptions};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use regex::Regex;
use serde_json::{Map, Value};
use ureq::AgentBuilder;

use crate::actions::{VerifyCheck, repeat_count, select_run, validate};
use crate::config::{Config, Mode, OutputMode, SYSTEM_PROMPT};
use crate::jsonfmt;
use crate::util::{truncate_chars, truthy};

fn object(fields: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in fields {
        map.insert(key.to_owned(), value);
    }
    Value::Object(map)
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().cloned().map(Value::String).collect())
}

fn integer(value: i32) -> Value {
    Value::from(value)
}

fn http_json(url: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
    let agent = AgentBuilder::new().timeout(timeout).build();
    let result = if let Some(payload) = body {
        let encoded = jsonfmt::compact(payload)?;
        agent
            .post(url)
            .set("Content-Type", "application/json")
            .send_string(&encoded)
    } else {
        agent.get(url).call()
    };
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            return Err(format!("HTTP Error {code}: {}", response.status_text()));
        }
        Err(other) => return Err(other.to_string()),
    };
    response
        .into_json::<Value>()
        .map_err(|error| error.to_string())
}

pub fn model_health(config: &Config) -> bool {
    let agent = AgentBuilder::new()
        .timeout(Duration::from_millis(1500))
        .build();
    match agent.get(&config.model_health_url()).call() {
        Ok(response) => response.status() == 200,
        Err(_) => false,
    }
}

pub fn model_server(config: &Config) -> (bool, Option<String>) {
    if model_health(config) {
        return (true, None);
    }
    if !config.model_bin.exists() {
        return (
            false,
            Some(format!(
                "llama-server not found: {}",
                config.model_bin.display()
            )),
        );
    }
    if !config.model_gguf.exists() {
        return (
            false,
            Some(format!(
                "model GGUF not found: {} (run scripts/install-model.sh or set VOX_MODEL_GGUF)",
                config.model_gguf.display()
            )),
        );
    }
    let port = u16::try_from(config.model_port).unwrap_or(0);
    if let Ok(address) = format!("127.0.0.1:{port}").parse::<SocketAddr>()
        && TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok()
    {
        return (
            false,
            Some(format!(
                "port {} is occupied but has no health response",
                config.model_port
            )),
        );
    }
    if let Err(error) = fs::create_dir_all(&config.cache_dir) {
        return (false, Some(error.to_string()));
    }
    let log_path = config.cache_dir.join("server.log");
    let log = match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(file) => file,
        Err(error) => return (false, Some(error.to_string())),
    };
    let log_for_err = match log.try_clone() {
        Ok(file) => file,
        Err(error) => return (false, Some(error.to_string())),
    };
    let mut command = Command::new(&config.model_bin);
    command
        .arg("-m")
        .arg(&config.model_gguf)
        .args([
            "-c",
            "512",
            "-ngl",
            "99",
            "--jinja",
            "-t",
            "4",
            "--host",
            "127.0.0.1",
        ])
        .arg("--port")
        .arg(config.model_port.to_string())
        .args(["--sleep-idle-seconds", "300"])
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_for_err));
    command.process_group(0);
    if let Err(error) = command.spawn() {
        return (
            false,
            Some(format!(
                "model server did not start on port {}: {error}",
                config.model_port
            )),
        );
    }
    for _ in 0..240 {
        thread::sleep(Duration::from_millis(500));
        if model_health(config) {
            return (true, None);
        }
    }
    (
        false,
        Some(format!(
            "model server did not start on port {}; see {}",
            config.model_port,
            log_path.display()
        )),
    )
}

fn extract_json(value: Option<&Value>) -> Option<Value> {
    let Some(Value::String(text)) = value else {
        return None;
    };
    if text.is_empty() {
        return None;
    }
    let text = text.trim();
    if let Ok(parsed) = serde_json::from_str::<Value>(text)
        && parsed.is_object()
        && parsed.get("action").is_some()
    {
        return Some(parsed);
    }
    let mut start = text.find('{');
    while let Some(begin) = start {
        let mut end = text.rfind('}');
        while let Some(finish) = end {
            if finish <= begin {
                break;
            }
            if let Ok(parsed) = serde_json::from_str::<Value>(&text[begin..=finish])
                && parsed.is_object()
                && parsed.get("action").is_some()
            {
                return Some(parsed);
            }
            end = text
                .get(begin..finish)
                .and_then(|slice| slice.rfind('}'))
                .map(|offset| begin + offset);
        }
        start = text
            .get(begin + 1..)
            .and_then(|rest| rest.find('{'))
            .map(|offset| begin + 1 + offset);
    }
    None
}

fn ask_model(config: &Config, text: &str) -> (Option<Value>, Option<String>) {
    let (ready, error) = model_server(config);
    if !ready {
        return (None, error);
    }
    let body = object(vec![
        (
            "messages",
            Value::Array(vec![
                object(vec![
                    ("role", Value::String("system".to_owned())),
                    ("content", Value::String(SYSTEM_PROMPT.to_owned())),
                ]),
                object(vec![
                    ("role", Value::String("user".to_owned())),
                    ("content", Value::String(text.to_owned())),
                ]),
            ]),
        ),
        ("temperature", Value::from(0)),
        ("max_tokens", Value::from(64)),
        (
            "chat_template_kwargs",
            object(vec![("enable_thinking", Value::Bool(false))]),
        ),
    ]);
    let response = match http_json(&config.chat_url(), Some(&body), Duration::from_secs(90)) {
        Ok(value) => value,
        Err(error) => return (None, Some(format!("model request failed: {error}"))),
    };
    let choice = response
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let message = choice
        .get("message")
        .filter(|value| truthy(value))
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let decision = extract_json(message.get("content"))
        .or_else(|| extract_json(message.get("reasoning_content")));
    if let Some(decision) = decision {
        return (Some(decision), None);
    }
    let content = message
        .get("content")
        .map_or_else(|| "None".to_owned(), jsonfmt::py_str);
    let snippet = truncate_chars(&content, 120);
    (
        None,
        Some(format!(
            "no JSON from model: {}",
            jsonfmt::repr(&Value::String(snippet))
        )),
    )
}

fn split_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)[.;!?]+|\b(?:after that|and then|then|afterwards|also)\b").ok()
    })
    .as_ref()
}

fn and_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s+and\s+").ok())
        .as_ref()
}

fn action_signal_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)\b(?:open|close|launch|start|set|turn|switch|change|make|put|raise|lower|increase|",
            r"decrease|mute|unmute|silence|play|pause|next|previous|stop|skip|copy|paste|",
            r"lock|log|shut|sleep|wake|brighten|dim|toggle|hide|show|select|capture|take|",
            r"go|move|browse|volume|brightness|theme|wallpaper|clipboard|workspace|screenshot)\b"
        ))
        .ok()
    })
    .as_ref()
}

fn find_and(text: &str, start: usize) -> Option<(usize, usize)> {
    let regex = and_regex()?;
    let slice = text.get(start..)?;
    let found = regex.find(slice)?;
    Some((start + found.start(), start + found.end()))
}

fn has_signal(text: &str) -> bool {
    action_signal_regex().is_some_and(|regex| regex.is_match(text))
}

fn split_and(text: &str) -> Vec<String> {
    let Some((start, end)) = find_and(text, 0) else {
        return vec![text.to_owned()];
    };
    let left = text.get(..start).unwrap_or("").trim();
    let right = text.get(end..).unwrap_or("").trim();
    if has_signal(left) && has_signal(right) {
        let mut result = split_and(left);
        result.extend(split_and(right));
        return result;
    }
    let mut next = find_and(text, end);
    while let Some((next_start, next_end)) = next {
        let left2 = text.get(..next_start).unwrap_or("").trim();
        let right2 = text.get(next_end..).unwrap_or("").trim();
        if has_signal(left2) && has_signal(right2) {
            let mut result = split_and(left2);
            result.extend(split_and(right2));
            return result;
        }
        next = find_and(text, next_end);
    }
    vec![text.to_owned()]
}

pub fn split_parts(text: &str) -> Vec<String> {
    let Some(regex) = split_regex() else {
        return vec![text.to_owned()];
    };
    let mut result = Vec::new();
    for piece in regex.split(text) {
        let trimmed = piece.trim_matches(|character| matches!(character, ' ' | ',' | '-' | '\t'));
        if trimmed.is_empty() {
            continue;
        }
        result.extend(split_and(trimmed));
    }
    if result.is_empty() {
        vec![text.to_owned()]
    } else {
        result
    }
}

fn args_value(args: &Map<String, Value>) -> Value {
    Value::Object(args.clone())
}

fn error_result(
    text: &str,
    action: Value,
    args: &Map<String, Value>,
    rc: i32,
    error: &str,
) -> Value {
    object(vec![
        ("ok", Value::Bool(false)),
        ("text", Value::String(text.to_owned())),
        ("action", action),
        ("args", args_value(args)),
        ("command", Value::String(String::new())),
        ("rc", integer(rc)),
        ("error", Value::String(error.to_owned())),
    ])
}

fn run_single(config: &Config, text: &str, mode: Mode) -> (Value, i32) {
    let (decision, error) = ask_model(config, text);
    let Some(decision) = decision else {
        return (
            error_result(
                text,
                Value::Null,
                &Map::new(),
                1,
                &error.unwrap_or_else(|| "model error".to_owned()),
            ),
            1,
        );
    };
    let name_value = decision.get("action").cloned().unwrap_or(Value::Null);
    let none = matches!(&name_value, Value::Null)
        || matches!(&name_value, Value::String(name) if name == "none");
    let mut args = decision
        .get("args")
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty())
        .cloned()
        .unwrap_or_default();
    if none {
        return (
            object(vec![
                ("ok", Value::Bool(true)),
                ("text", Value::String(text.to_owned())),
                ("action", Value::String("none".to_owned())),
                ("args", args_value(&args)),
                ("command", Value::String(String::new())),
                ("rc", integer(0)),
                ("message", Value::String("no matching action".to_owned())),
            ]),
            0,
        );
    }
    let name_text = jsonfmt::py_str(&name_value);
    let Some(action) = name_value
        .as_str()
        .and_then(|name| config.actions.get(name))
    else {
        return (
            error_result(
                text,
                name_value,
                &args,
                2,
                &format!("unknown action: {name_text}"),
            ),
            2,
        );
    };
    if let Some(error) = validate(action, &mut args) {
        return (error_result(text, name_value, &args, 2, &error), 2);
    }
    let (command, error) = select_run(action, &config.app_dir, &args, VerifyCheck::Yes);
    let Some(command) = command else {
        let error = error.unwrap_or_else(|| "no applicable runner on this machine".to_owned());
        return (error_result(text, name_value, &args, 3, &error), 3);
    };
    let count = repeat_count(action, &config.app_dir, &args);
    if mode == Mode::Dry {
        return (
            object(vec![
                ("ok", Value::Bool(true)),
                ("text", Value::String(text.to_owned())),
                ("action", name_value),
                ("args", args_value(&args)),
                ("command", string_array(&command)),
                ("repeat", Value::from(u64::try_from(count).unwrap_or(0))),
                ("rc", integer(0)),
                ("output", Value::String(String::new())),
            ]),
            0,
        );
    }
    let mut return_code = 0_i32;
    let mut output = String::new();
    for index in 0..count {
        let Some(program) = command.first() else {
            return_code = 3;
            output = "empty command".to_owned();
            break;
        };
        match Command::new(program).args(&command[1..]).output() {
            Ok(result) => {
                return_code = result.status.code().unwrap_or(1);
                let stdout = String::from_utf8_lossy(&result.stdout);
                let stderr = String::from_utf8_lossy(&result.stderr);
                output = format!("{stdout}{stderr}").trim().to_owned();
            }
            Err(error) => {
                return_code = 1;
                output = error.to_string();
            }
        }
        if return_code != 0 {
            break;
        }
        if index + 1 < count {
            thread::sleep(Duration::from_millis(150));
        }
    }
    (
        object(vec![
            ("ok", Value::Bool(return_code == 0)),
            ("text", Value::String(text.to_owned())),
            ("action", name_value),
            ("args", args_value(&args)),
            ("command", string_array(&command)),
            ("rc", integer(return_code)),
            ("output", Value::String(truncate_chars(&output, 400))),
        ]),
        return_code,
    )
}

fn emit_result(result: &Value, return_code: i32, output_mode: OutputMode) -> i32 {
    if output_mode == OutputMode::Json {
        if let Ok(encoded) = jsonfmt::compact(result) {
            println!("{encoded}");
        }
    } else if result.get("error").is_some_and(truthy) {
        let error = result
            .get("error")
            .map_or_else(String::new, jsonfmt::py_str);
        eprintln!("error: {error}");
    } else if result.get("action").and_then(Value::as_str) == Some("none") {
        println!("no matching action");
    } else {
        let action = result
            .get("action")
            .map_or_else(String::new, jsonfmt::py_str);
        let args = result
            .get("args")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));
        let encoded_args = jsonfmt::compact(&args).unwrap_or_else(|_| "{}".to_owned());
        println!("action: {action} {encoded_args}");
        if let Some(output) = result.get("output").filter(|value| truthy(value)) {
            let text = jsonfmt::py_str(output);
            println!("{}", truncate_chars(&text, 200));
        }
    }
    return_code
}

pub fn handle_ask(config: &Config, text: &str, mode: Mode, output_mode: OutputMode) -> i32 {
    let parts = split_parts(text);
    if parts.len() == 1 {
        let (result, return_code) = run_single(config, text, mode);
        return emit_result(&result, return_code, output_mode);
    }
    let mut steps = Vec::new();
    for part in &parts {
        let (result, _) = run_single(config, part, mode);
        steps.push(result);
    }
    let ok = steps.iter().all(|step| step.get("ok").is_some_and(truthy));
    if output_mode == OutputMode::Json {
        let payload = object(vec![
            ("ok", Value::Bool(ok)),
            ("text", Value::String(text.to_owned())),
            ("action", Value::String("multi".to_owned())),
            ("steps", Value::Array(steps)),
        ]);
        if let Ok(encoded) = jsonfmt::compact(&payload) {
            println!("{encoded}");
        }
    } else {
        println!("multi action: {} steps", steps.len());
        for (index, step) in steps.iter().enumerate() {
            let step_text = step.get("text").map_or_else(String::new, jsonfmt::py_str);
            if step.get("error").is_some_and(truthy) {
                let error = step.get("error").map_or_else(String::new, jsonfmt::py_str);
                eprintln!("  {}. {step_text} -> error: {error}", index + 1);
            } else if step.get("action").and_then(Value::as_str) == Some("none") {
                println!("  {}. {step_text} -> no matching action", index + 1);
            } else {
                let action = step.get("action").map_or_else(String::new, jsonfmt::py_str);
                let args = step
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Map::new()));
                let encoded_args = jsonfmt::compact(&args).unwrap_or_else(|_| "{}".to_owned());
                let suffix = if mode == Mode::Dry && step.get("command").is_some_and(truthy) {
                    format!(
                        "  {}",
                        jsonfmt::py_str(step.get("command").unwrap_or(&Value::Null))
                    )
                } else {
                    String::new()
                };
                println!(
                    "  {}. {step_text} -> {action} {encoded_args}{suffix}",
                    index + 1
                );
            }
        }
    }
    if ok { 0 } else { 1 }
}

fn format_gigabytes(bytes: u64) -> String {
    let gib = bytes.to_string().parse::<f64>().unwrap_or(0.0) / 1_073_741_824.0;
    format!("{gib:.2}")
}

pub fn model_command(config: &Config, argv: &[String]) -> i32 {
    let sub = argv.first().map_or("status", String::as_str);
    if sub == "path" {
        println!("{}", config.model_gguf.display());
        return 0;
    }
    if sub == "status" {
        let json_mode = argv.iter().any(|arg| arg == "--json");
        let exists = config.model_gguf.is_file();
        let size = if exists {
            fs::metadata(&config.model_gguf)
                .map(|metadata| metadata.len())
                .unwrap_or(0)
        } else {
            0
        };
        let ready = model_health(config);
        if json_mode {
            let payload = object(vec![
                (
                    "path",
                    Value::String(config.model_gguf.to_string_lossy().into_owned()),
                ),
                ("exists", Value::Bool(exists)),
                ("bytes", Value::from(size)),
                ("server_ready", Value::Bool(ready)),
                ("model_url", Value::String(config.model_url.clone())),
            ]);
            if let Ok(encoded) = jsonfmt::compact(&payload) {
                println!("{encoded}");
            }
        } else {
            let state = if exists { "present" } else { "missing" };
            let size_text = if exists {
                format!(", {} GB", format_gigabytes(size))
            } else {
                String::new()
            };
            println!(
                "Model:  {} ({state}{size_text})",
                config.model_gguf.display()
            );
            println!(
                "Server: {} at {}",
                if ready { "running" } else { "not running" },
                config.model_url
            );
            if !exists {
                println!("Install with: vox model install");
            }
        }
        return 0;
    }
    if sub == "install" {
        let script = config.app_dir.join("scripts").join("install-model.sh");
        if !script.is_file() {
            eprintln!("error: installer not found: {}", script.display());
            return 2;
        }
        match Command::new(&script)
            .args(argv.iter().skip(1).filter(|arg| *arg != "--json"))
            .status()
        {
            Ok(status) => status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("error: {error}");
                2
            }
        }
    } else {
        eprintln!("error: unknown model command: {sub}");
        eprintln!("usage: vox model status|install|path");
        2
    }
}
// Tests for the Rust decision helpers.
//
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn extract_text(text: &str) -> Option<Value> {
        extract_json(Some(&Value::String(text.to_owned())))
    }

    #[test]
    fn extracts_plain_json() {
        let decision = extract_text(r#"{"action":"volume","args":{"level":30}}"#);
        assert_eq!(
            decision,
            Some(json!({"action": "volume", "args": {"level": 30}}))
        );
    }

    #[test]
    fn extracts_fenced_and_reasoning_json() {
        let fenced = "```json\n{\"action\":\"volume\",\"args\":{\"level\": 20}}\n```";
        assert_eq!(
            extract_text(fenced),
            Some(json!({"action": "volume", "args": {"level": 20}}))
        );
        assert!(extract_text("I thought about it: no JSON here").is_none());
        assert_eq!(
            extract_text("thinking {\"action\":\"none\"} done"),
            Some(json!({"action": "none"}))
        );
    }

    #[test]
    fn rejects_non_action_json() {
        assert!(extract_text(r#"{"foo":"bar"}"#).is_none());
        assert!(extract_text("{}").is_none());
        assert!(extract_text("").is_none());
        assert!(extract_text("[1,2]").is_none());
        assert!(extract_json(None).is_none());
        assert!(extract_json(Some(&json!(42))).is_none());
    }

    #[test]
    fn splits_sentences_and_compound_actions() {
        assert_eq!(
            split_parts("set volume to 30 and open spotify"),
            vec!["set volume to 30", "open spotify"]
        );
        assert_eq!(
            split_parts("set volume to 30; open spotify"),
            vec!["set volume to 30", "open spotify"]
        );
        assert_eq!(
            split_parts("set volume to 30 and the weather is nice"),
            vec!["set volume to 30 and the weather is nice"]
        );
        assert_eq!(split_parts("hello world"), vec!["hello world"]);
    }
}
