#![expect(
    unsafe_code,
    reason = "POSIX signals are delivered through libc; std has no safe signal-send API"
)]

use std::env;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::Value;

use crate::jsonfmt;

pub fn now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64())
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

pub fn expanduser(path: &str) -> String {
    if path == "~" {
        home_dir().to_string_lossy().into_owned()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home_dir().join(rest).to_string_lossy().into_owned()
    } else {
        path.to_owned()
    }
}

/// Locate the application directory, including when running from `target/release`.
pub fn locate_app_dir() -> PathBuf {
    let Ok(exe) = env::current_exe() else {
        return PathBuf::from(".");
    };
    let resolved = exe.canonicalize().unwrap_or_else(|_| exe.clone());
    let Some(parent) = resolved.parent() else {
        return PathBuf::from(".");
    };
    let mut cursor = parent;
    for _ in 0..6 {
        if cursor.join("actions").is_dir() {
            return cursor.to_path_buf();
        }
        let Some(next) = cursor.parent() else {
            break;
        };
        cursor = next;
    }
    parent.to_path_buf()
}

pub fn find_in_path(command: &str) -> Option<PathBuf> {
    if command.is_empty() {
        return None;
    }
    if command.contains('/') {
        let path = PathBuf::from(command);
        return is_executable(&path).then_some(path);
    }
    let path_var = env::var_os("PATH")?;
    for directory in env::split_paths(&path_var) {
        let candidate = directory.join(command);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

pub fn command_exists(command: &str) -> bool {
    find_in_path(command).is_some()
}

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(items) => !items.is_empty(),
    }
}

pub fn process_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: kill with signal 0 only probes whether the pid exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

pub fn send_signal(pid: i32, signal: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: kill only delivers a signal to the provided pid.
    unsafe { libc::kill(pid, signal) == 0 }
}

pub fn expand(value: &str, app_dir: &Path, args: &serde_json::Map<String, Value>) -> String {
    let mut expanded = value.replace("{repo}", &app_dir.to_string_lossy());
    for (key, val) in args {
        let replacement = jsonfmt::py_str(val);
        expanded = expanded.replace(&format!("{{{key}}}"), &replacement);
    }
    expanded
}

pub fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub fn sequence_ratio(left: &str, right: &str) -> f64 {
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    if left_chars.is_empty() && right_chars.is_empty() {
        return 1.0;
    }
    let matches = sequence_matches(&left_chars, &right_chars);
    let total = left_chars.len() + right_chars.len();
    if total == 0 {
        return 1.0;
    }
    f64::from(u32::try_from(2 * matches).unwrap_or(u32::MAX))
        / f64::from(u32::try_from(total).unwrap_or(u32::MAX))
}

fn sequence_matches(left: &[char], right: &[char]) -> usize {
    // Longest common subsequence in a rolling row is enough for close-match ranking.
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    let mut previous = vec![0_usize; right.len() + 1];
    let mut current = vec![0_usize; right.len() + 1];
    for lch in left {
        for (index, rch) in right.iter().enumerate() {
            current[index + 1] = if lch == rch {
                previous[index] + 1
            } else {
                previous[index + 1].max(current[index])
            };
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

pub fn close_matches(name: &str, candidates: &[String]) -> Vec<String> {
    let mut scored: Vec<(f64, String)> = candidates
        .iter()
        .map(|candidate| (sequence_ratio(name, candidate), candidate.clone()))
        .filter(|(score, _)| *score >= 0.45)
        .collect();
    scored.sort_by(|left, right| {
        right
            .0
            .partial_cmp(&left.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.1.cmp(&left.1))
    });
    scored.into_iter().take(3).map(|(_, word)| word).collect()
}

pub fn scheme_regex() -> Option<&'static Regex> {
    static RE: std::sync::OnceLock<Option<Regex>> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.\-]*:").ok())
        .as_ref()
}

/// Python `urllib.parse.quote_plus` with safe=''.
pub fn quote_plus(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(char::from(*byte));
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}
