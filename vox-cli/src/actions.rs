use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::config::{Config, Mode, VERSION};
use crate::jsonfmt;
use crate::util::{
    close_matches, command_exists, expand, expanduser, quote_plus, scheme_regex, truncate_chars,
    truthy,
};

#[derive(Debug, Clone)]
pub struct Spec {
    pub kind: String,
    pub required: bool,
    pub default: Option<Value>,
    pub min: Option<Value>,
    pub max: Option<Value>,
    pub values: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct RunLine {
    pub condition: Option<String>,
    pub exec: Vec<String>,
    pub repeat: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub name: String,
    pub description: Value,
    pub params: Map<String, Value>,
    pub specs: Vec<(String, Spec)>,
    pub run: Vec<RunLine>,
    pub check: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyCheck {
    Yes,
    No,
}

impl Action {
    fn from_value(value: &Value, fallback_name: &str) -> Option<Self> {
        let object = value.as_object()?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map_or_else(|| fallback_name.to_owned(), str::to_owned);
        let description = object
            .get("description")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new()));
        let params = object
            .get("params")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let specs = params
            .iter()
            .map(|(key, raw)| (key.clone(), parse_spec(raw)))
            .collect();
        let run = parse_run(object.get("run"));
        let check = object
            .get("check")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        Some(Self {
            name,
            description,
            params,
            specs,
            run,
            check,
        })
    }
}

fn parse_spec(raw: &Value) -> Spec {
    let Some(object) = raw.as_object() else {
        return Spec {
            kind: "string".to_owned(),
            required: true,
            default: None,
            min: None,
            max: None,
            values: None,
        };
    };
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("string")
        .to_owned();
    let required = object.get("required").is_none_or(truthy);
    Spec {
        kind,
        required,
        default: object.get("default").cloned(),
        min: object.get("min").cloned(),
        max: object.get("max").cloned(),
        values: object.get("values").cloned(),
    }
}

fn parse_run(raw: Option<&Value>) -> Vec<RunLine> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for item in items {
        if let Some(parts) = item.as_array() {
            lines.push(RunLine {
                condition: None,
                exec: parts.iter().map(jsonfmt::py_str).collect(),
                repeat: None,
            });
            continue;
        }
        let Some(object) = item.as_object() else {
            continue;
        };
        let Some(exec) = object.get("exec").and_then(Value::as_array) else {
            continue;
        };
        let condition = object
            .get("if")
            .filter(|value| truthy(value))
            .map(jsonfmt::py_str);
        lines.push(RunLine {
            condition,
            exec: exec.iter().map(jsonfmt::py_str).collect(),
            repeat: object.get("repeat").cloned(),
        });
    }
    lines
}

pub fn load_actions(directories: &[PathBuf]) -> BTreeMap<String, Action> {
    let mut actions = BTreeMap::new();
    for directory in directories {
        if !directory.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".json"))
            .collect();
        names.sort();
        for filename in names {
            let path = directory.join(&filename);
            let action = match fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    serde_json::from_str::<Value>(&text).map_err(|error| error.to_string())
                }) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("warning: could not read {filename}: {error}");
                    continue;
                }
            };
            let fallback = filename
                .strip_suffix(".json")
                .unwrap_or(&filename)
                .to_owned();
            if let Some(parsed) = Action::from_value(&action, &fallback) {
                actions.insert(parsed.name.clone(), parsed);
            }
        }
    }
    actions
}

pub fn condition_ok(expression: Option<&str>, app_dir: &Path, args: &Map<String, Value>) -> bool {
    let Some(expression) = expression.filter(|text| !text.is_empty()) else {
        return true;
    };
    let expression = expand(expression, app_dir, args);
    if let Some(command) = expression.strip_prefix("command:") {
        return command_exists(command);
    }
    if let Some(rest) = expression.strip_prefix("env:") {
        let (key, expected) = rest.split_once('=').unwrap_or((rest, ""));
        let current = env::var(key).unwrap_or_default();
        return if expected.is_empty() {
            !current.is_empty()
        } else {
            current == expected
        };
    }
    if let Some(path) = expression.strip_prefix("file:") {
        return Path::new(&expanduser(path)).exists();
    }
    false
}

pub fn validate(action: &Action, args: &mut Map<String, Value>) -> Option<String> {
    let mut unknown: Vec<String> = args
        .keys()
        .filter(|key| !action.specs.iter().any(|(name, _)| name == *key))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        unknown.sort();
        return Some(format!("unknown parameter: {}", unknown.join(", ")));
    }
    for (name, spec) in &action.specs {
        if !args.contains_key(name) {
            if let Some(default) = &spec.default {
                args.insert(name.clone(), default.clone());
            } else if spec.required {
                return Some(format!("missing parameter: {name} ({})", spec.kind));
            } else {
                continue;
            }
        }
        let Some(value) = args.get(name).cloned() else {
            continue;
        };
        if spec.kind == "int" {
            let Some(integer) = coerce_int(&value) else {
                return Some(format!(
                    "{name}: must be an integer (got: {})",
                    jsonfmt::repr(&value)
                ));
            };
            if let Some(min) = &spec.min
                && compare_integer(integer, min).is_some_and(|ordering| ordering.is_lt())
            {
                return Some(format!("{name}: must be at least {}", jsonfmt::py_str(min)));
            }
            if let Some(max) = &spec.max
                && compare_integer(integer, max).is_some_and(|ordering| ordering.is_gt())
            {
                return Some(format!("{name}: must be at most {}", jsonfmt::py_str(max)));
            }
            args.insert(name.clone(), Value::Number(integer.into()));
        } else if spec.kind == "bool" {
            let lowered = jsonfmt::py_str(&value).to_lowercase();
            let parsed = matches!(lowered.as_str(), "1" | "true" | "on" | "yes");
            args.insert(name.clone(), Value::Bool(parsed));
        } else if spec.kind == "path" {
            let path = expanduser(&jsonfmt::py_str(&value));
            if !Path::new(&path).exists() {
                return Some(format!("{name}: file not found: {path}"));
            }
            args.insert(name.clone(), Value::String(path));
        } else if spec.kind == "url" {
            let value = jsonfmt::py_str(&value);
            let value = value.trim();
            if value.is_empty() {
                return Some(format!("{name}: empty URL"));
            }
            let lowered = value.to_lowercase();
            let local = lowered.starts_with("localhost:")
                || lowered.starts_with("127.")
                || lowered.starts_with("192.168.")
                || lowered.starts_with("10.");
            let normalized = if let Some((scheme, _)) = value.split_once("://") {
                if !matches!(scheme.to_lowercase().as_str(), "http" | "https") {
                    return Some(format!("{name}: only http/https URLs are supported"));
                }
                value.to_owned()
            } else if local {
                format!("http://{value}")
            } else if scheme_regex().is_some_and(|pattern| pattern.is_match(value)) {
                return Some(format!("{name}: only http/https URLs are supported"));
            } else if value.contains('.') && !value.contains(' ') {
                format!("https://{value}")
            } else {
                format!("https://www.google.com/search?q={}", quote_plus(value))
            };
            args.insert(name.clone(), Value::String(normalized.replace(' ', "%20")));
        } else {
            let value = jsonfmt::py_str(&value);
            if let Some(Value::Array(values)) = &spec.values {
                let candidate = Value::String(value.clone());
                if !values.iter().any(|entry| entry == &candidate) {
                    let listed = values
                        .iter()
                        .map(jsonfmt::py_str)
                        .collect::<Vec<_>>()
                        .join(", ");
                    return Some(format!("{name}: must be one of: {listed}"));
                }
            }
            args.insert(name.clone(), Value::String(value));
        }
    }
    None
}

fn coerce_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Some(integer)
            } else if let Some(unsigned) = number.as_u64() {
                i64::try_from(unsigned).ok()
            } else {
                number
                    .as_f64()
                    .filter(|float| float.is_finite())
                    .and_then(|float| format!("{:.0}", float.trunc()).parse::<i64>().ok())
            }
        }
        Value::String(text) => text.trim().parse::<i64>().ok(),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn compare_integer(integer: i64, bound: &Value) -> Option<std::cmp::Ordering> {
    if let Some(bound_int) = bound.as_i64() {
        return Some(integer.cmp(&bound_int));
    }
    let bound_float = bound.as_f64()?;
    let integer_float = serde_json::Number::from(integer).as_f64()?;
    integer_float.partial_cmp(&bound_float)
}

pub fn repeat_count(action: &Action, app_dir: &Path, args: &Map<String, Value>) -> usize {
    for line in &action.run {
        if !condition_ok(line.condition.as_deref(), app_dir, args) {
            continue;
        }
        let Some(repeat) = &line.repeat else {
            return 1;
        };
        let expanded = expand(&jsonfmt::py_str(repeat), app_dir, args);
        let Ok(value) = expanded.trim().parse::<i64>() else {
            return 1;
        };
        let clamped = value.clamp(1, 20);
        return usize::try_from(clamped).unwrap_or(1);
    }
    1
}

pub fn select_run(
    action: &Action,
    app_dir: &Path,
    args: &Map<String, Value>,
    verify: VerifyCheck,
) -> (Option<Vec<String>>, Option<String>) {
    if verify == VerifyCheck::Yes
        && let Some(check) = &action.check
        && !condition_ok(Some(check), app_dir, args)
    {
        return (
            None,
            Some(format!(
                "required command not found: {}",
                expand(check, app_dir, args)
            )),
        );
    }
    for line in &action.run {
        if condition_ok(line.condition.as_deref(), app_dir, args) {
            let command = line
                .exec
                .iter()
                .map(|part| expand(part, app_dir, args))
                .collect();
            return (Some(command), None);
        }
    }
    (
        None,
        Some("no applicable runner on this machine".to_owned()),
    )
}

pub fn execute(action: &Action, app_dir: &Path, args: &mut Map<String, Value>, mode: Mode) -> i32 {
    if let Some(error) = validate(action, args) {
        eprintln!("error: {error}");
        return 2;
    }
    let (command, error) = select_run(action, app_dir, args, VerifyCheck::Yes);
    let Some(command) = command else {
        eprintln!(
            "error: {}",
            error.unwrap_or_else(|| "no applicable runner on this machine".to_owned())
        );
        return 3;
    };
    let count = repeat_count(action, app_dir, args);
    if mode == Mode::Dry {
        let suffix = if count > 1 {
            format!("  (x{count})")
        } else {
            String::new()
        };
        println!("{}{suffix}", command.join(" "));
        return 0;
    }
    let Some(program) = command.first() else {
        eprintln!("error: empty command");
        return 3;
    };
    let mut return_code = 0_i32;
    for index in 0..count {
        match Command::new(program).args(&command[1..]).status() {
            Ok(status) => return_code = status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("error: {error}");
                return_code = 1;
            }
        }
        if return_code != 0 {
            break;
        }
        if index + 1 < count {
            thread::sleep(Duration::from_millis(150));
        }
    }
    return_code
}

pub fn list_actions(actions: &BTreeMap<String, Action>) -> Result<String, String> {
    let mut list = Vec::new();
    for name in actions.keys() {
        let Some(action) = actions.get(name) else {
            continue;
        };
        let mut entry = Map::new();
        entry.insert("name".to_owned(), Value::String(name.clone()));
        entry.insert("description".to_owned(), action.description.clone());
        entry.insert("params".to_owned(), Value::Object(action.params.clone()));
        list.push(Value::Object(entry));
    }
    let mut output = Map::new();
    output.insert("version".to_owned(), Value::from(1));
    output.insert("actions".to_owned(), Value::Array(list));
    jsonfmt::pretty(&Value::Object(output))
}

pub fn doctor(config: &Config) {
    for (name, action) in &config.actions {
        let mut sample = Map::new();
        for (key, spec) in &action.specs {
            let value = spec.default.clone().unwrap_or_else(|| {
                if spec.kind == "int" {
                    Value::from(1)
                } else {
                    Value::String(format!("<{key}>"))
                }
            });
            sample.insert(key.clone(), value);
        }
        let (command, error) = select_run(action, &config.app_dir, &sample, VerifyCheck::No);
        if let Some(error) = error {
            println!("MISS  {name:20} {error}");
        } else {
            let command = command.unwrap_or_default().join(" ");
            println!("OK    {name:20} {}", truncate_chars(&command, 90));
        }
    }
    let checks: [(&str, PathBuf); 4] = [
        ("model-gguf", config.model_gguf.clone()),
        ("llama-server", config.model_bin.clone()),
        ("whisper-cli", config.stt_bin.clone()),
        ("whisper-model", config.stt_model.clone()),
    ];
    for (name, path) in checks {
        let status = if path.exists() { "OK   " } else { "MISS " };
        println!("{status} {name:20} {}", path.display());
    }
}

pub fn help_text(actions: &BTreeMap<String, Action>) {
    println!("vox {VERSION} - desktop control\n");
    println!("usage:   vox <action> [params...]   [--dry-run]");
    println!("          vox call '{{\"action\":\"...\",\"args\":{{...}}}}'");
    println!("          vox ask \"set volume to 30\"   ask the model, run the action");
    println!("          vox dock                  open the floating dictation dock");
    println!("          vox listen start|stop|cancel|status  local whisper dictation");
    println!("          vox model status|install|path  decision model management\n");
    println!("actions:");
    for (name, action) in actions {
        let params = action
            .specs
            .iter()
            .map(|(key, spec)| format!("<{key}:{}>", spec.kind))
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "  {name:20} {params:28} {}",
            jsonfmt::py_str(&action.description)
        );
    }
}

pub fn run_action(config: &Config, name: &str, args: &mut Map<String, Value>, mode: Mode) -> i32 {
    let Some(action) = config.actions.get(name) else {
        let candidates: Vec<String> = config.actions.keys().cloned().collect();
        let similar = close_matches(name, &candidates);
        eprintln!("error: unknown action: {name}");
        if !similar.is_empty() {
            eprintln!("maybe: {}", similar.join(", "));
        }
        return 2;
    };
    execute(action, &config.app_dir, args, mode)
}

/// Helper used by `call`: convert a JSON object into action args.
pub fn args_from_decision(decision: &Value) -> Option<Map<String, Value>> {
    let object = decision.as_object()?;
    if let Some(nested) = object.get("args").and_then(Value::as_object)
        && !nested.is_empty()
    {
        return Some(nested.clone());
    }
    let mut args = Map::new();
    for (key, value) in object {
        if key != "action" && key != "name" {
            args.insert(key.clone(), value.clone());
        }
    }
    Some(args)
}
