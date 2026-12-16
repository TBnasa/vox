mod actions;
mod config;
mod jsonfmt;
mod listen;
mod model;
mod util;

use std::env;
use std::io::{self, Read};
use std::process;

use serde_json::{Map, Value};

use crate::actions::{args_from_decision, doctor, execute, help_text, list_actions, run_action};
use crate::config::{Config, Mode, OutputMode, VERSION};
use crate::listen::{listen, open_dock};
use crate::model::{handle_ask, model_command};
use crate::util::{close_matches, truthy};

fn run() -> i32 {
    let config = Config::load();
    let mut argv: Vec<String> = env::args().skip(1).collect();
    let mode = if argv.iter().any(|arg| arg == "--dry-run") {
        Mode::Dry
    } else {
        Mode::Run
    };
    argv.retain(|arg| arg != "--dry-run");

    let Some(first) = argv.first() else {
        help_text(&config.actions);
        return 0;
    };

    if matches!(first.as_str(), "help" | "-h" | "--help") {
        help_text(&config.actions);
        return 0;
    }
    if first == "--version" {
        println!("{VERSION}");
        return 0;
    }
    if first == "--list" {
        match list_actions(&config.actions) {
            Ok(output) => {
                println!("{output}");
                return 0;
            }
            Err(error) => {
                eprintln!("error: {error}");
                return 1;
            }
        }
    }
    if first == "--doctor" {
        doctor(&config);
        return 0;
    }
    if first == "call" {
        let Some(raw) = argv.get(1) else {
            eprintln!("error: provide JSON");
            return 2;
        };
        let decision: Value = match serde_json::from_str(raw) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("error: could not parse JSON: {error}");
                return 2;
            }
        };
        let Some(object) = decision.as_object() else {
            eprintln!("error: could not parse JSON: decision must be an object");
            return 2;
        };
        let action_field = object.get("action");
        let name = if action_field.is_some_and(truthy) {
            action_field.cloned().unwrap_or(Value::Null)
        } else {
            object.get("name").cloned().unwrap_or(Value::Null)
        };
        let Some(action) = name.as_str().and_then(|key| config.actions.get(key)) else {
            eprintln!("error: unknown action: {}", jsonfmt::py_str(&name));
            return 2;
        };
        let Some(mut args) = args_from_decision(&decision) else {
            eprintln!("error: could not parse JSON: decision must be an object");
            return 2;
        };
        return execute(action, &config.app_dir, &mut args, mode);
    }
    if first == "ask" {
        let output_mode = if argv.iter().any(|arg| arg == "--json") {
            OutputMode::Json
        } else {
            OutputMode::Text
        };
        let words: Vec<&str> = argv
            .iter()
            .skip(1)
            .filter(|arg| arg.as_str() != "--json" && arg.as_str() != "--")
            .map(String::as_str)
            .collect();
        let mut text = words.join(" ").trim().to_owned();
        if text.is_empty() || text == "-" {
            let mut buffer = String::new();
            if let Err(error) = io::stdin().read_to_string(&mut buffer) {
                eprintln!("warning: could not read stdin: {error}");
            }
            text = buffer.trim().to_owned();
        }
        if text.is_empty() {
            eprintln!("error: provide text");
            return 2;
        }
        return handle_ask(&config, &text, mode, output_mode);
    }
    if first == "listen" {
        let output_mode = if argv.iter().any(|arg| arg == "--json") {
            OutputMode::Json
        } else {
            OutputMode::Text
        };
        let rest: Vec<&str> = argv
            .iter()
            .skip(1)
            .filter(|arg| arg.as_str() != "--json")
            .map(String::as_str)
            .collect();
        let command = rest.first().copied().unwrap_or("status");
        return listen(&config, command, output_mode);
    }
    if first == "dock" {
        return open_dock(&config);
    }
    if first == "model" {
        return model_command(&config, &argv[1..]);
    }

    let name = first.as_str();
    let Some(action) = config.actions.get(name) else {
        let candidates: Vec<String> = config.actions.keys().cloned().collect();
        let similar = close_matches(name, &candidates);
        eprintln!("error: unknown action: {name}");
        if !similar.is_empty() {
            eprintln!("maybe: {}", similar.join(", "));
        }
        return 2;
    };
    let order: Vec<String> = action.params.keys().cloned().collect();
    let mut args = Map::new();
    let mut positional: Vec<String> = Vec::new();
    for item in argv.iter().skip(1) {
        if item.starts_with("--") && item.contains('=') {
            let rest = &item[2..];
            let (key, value) = rest.split_once('=').unwrap_or((rest, ""));
            args.insert(key.to_owned(), Value::String(value.to_owned()));
        } else {
            positional.push(item.clone());
        }
    }
    if !positional.is_empty() && !order.is_empty() {
        for (key, value) in order.iter().zip(positional.iter()) {
            if !args.contains_key(key) {
                args.insert(key.clone(), Value::String(value.clone()));
            }
        }
    }
    run_action(&config, name, &mut args, mode)
}

fn main() {
    process::exit(run());
}
