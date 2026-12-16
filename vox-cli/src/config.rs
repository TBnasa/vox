use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use crate::actions::{Action, load_actions};
use crate::util::{find_in_path, home_dir, locate_app_dir};

pub const VERSION: &str = "0.8.0";
pub const MODEL_NAMES: [&str; 4] = [
    "LFM3-1.7B-vox-q4_k_m.gguf",
    "LFM3-1.7B-vox-Q4_K_M.gguf",
    "LFM3-1.7B-vox-Q4_K_M-imat.gguf",
    "LFM3-1.7B-vox-bf16.gguf",
];
pub const SYSTEM_PROMPT: &str = "You are a desktop control assistant. Convert the user's Turkish or English request into a JSON action: {\"action\":\"<name>\",\"args\":{...}}. If no action matches: {\"action\":\"none\"}. Only JSON.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dry,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Json,
    Text,
}

#[derive(Debug)]
pub struct Config {
    pub app_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub model_url: String,
    pub model_gguf: PathBuf,
    pub model_bin: PathBuf,
    pub model_port: i32,
    pub stt_bin: PathBuf,
    pub stt_model: PathBuf,
    pub stt_lang: String,
    pub stt_runtime: PathBuf,
    pub stt_cache: PathBuf,
    pub stt_rms: f64,
    pub stt_source: String,
    pub actions: BTreeMap<String, Action>,
}

impl Config {
    pub fn load() -> Self {
        let app_dir = locate_app_dir();
        let home = home_dir();
        let data_dir = env::var_os("VOX_DATA_DIR")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || xdg_base("XDG_DATA_HOME", &home, ".local/share").join("vox"),
                PathBuf::from,
            );
        let config_dir = env::var_os("VOX_CONFIG_DIR")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || xdg_base("XDG_CONFIG_HOME", &home, ".config").join("vox"),
                PathBuf::from,
            );
        let cache_dir = env::var_os("VOX_CACHE_DIR")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || xdg_base("XDG_CACHE_HOME", &home, ".cache").join("vox"),
                PathBuf::from,
            );
        let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
            .filter(|value| !value.is_empty())
            .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);

        let model_url = nonempty_var("VOX_MODEL_URL")
            .unwrap_or_else(|| "http://127.0.0.1:8089/v1".to_owned())
            .trim_end_matches('/')
            .to_owned();

        let model_gguf =
            nonempty_var("VOX_MODEL_GGUF").map_or_else(|| default_model(&data_dir), PathBuf::from);
        let model_bin = nonempty_var("VOX_MODEL_BIN").map_or_else(
            || {
                find_in_path("llama-server")
                    .unwrap_or_else(|| data_dir.join("bin").join("llama-server"))
            },
            PathBuf::from,
        );
        let model_port = nonempty_var("VOX_MODEL_PORT")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(8089);

        let stt_bin = nonempty_var("VOX_STT_BIN").map_or_else(
            || {
                data_dir
                    .join("whisper")
                    .join("whisper.cpp")
                    .join("build")
                    .join("bin")
                    .join("whisper-cli")
            },
            PathBuf::from,
        );
        let stt_model = nonempty_var("VOX_STT_MODEL").map_or_else(
            || {
                data_dir
                    .join("whisper")
                    .join("whisper-large-v3-turbo-q8_0.bin")
            },
            PathBuf::from,
        );
        let stt_lang = nonempty_var("VOX_STT_LANG").unwrap_or_else(|| "tr".to_owned());
        let stt_runtime = runtime_dir.join("vox-listen.json");
        let stt_cache = cache_dir.join("listen");
        let stt_rms = nonempty_var("VOX_STT_RMS")
            .and_then(|value| value.parse::<i32>().ok())
            .map_or(450.0, f64::from);
        let stt_source = env::var("VOX_STT_SOURCE").unwrap_or_default();

        let actions = load_actions(&[app_dir.join("actions"), config_dir.join("actions")]);

        Self {
            app_dir,
            cache_dir,
            runtime_dir,
            model_url,
            model_gguf,
            model_bin,
            model_port,
            stt_bin,
            stt_model,
            stt_lang,
            stt_runtime,
            stt_cache,
            stt_rms,
            stt_source,
            actions,
        }
    }

    pub fn model_health_url(&self) -> String {
        let base = self.model_url.trim_end_matches('/');
        let base = base.strip_suffix("/v1").unwrap_or(base);
        format!("{base}/health")
    }

    pub fn chat_url(&self) -> String {
        let base = self.model_url.trim_end_matches('/');
        format!("{base}/chat/completions")
    }
}

fn xdg_base(variable: &str, home: &Path, fallback: &str) -> PathBuf {
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map_or_else(|| home.join(fallback), PathBuf::from)
}

fn nonempty_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn default_model(data_dir: &Path) -> PathBuf {
    let models = data_dir.join("models");
    for model_name in MODEL_NAMES {
        let candidate = models.join(model_name);
        if candidate.exists() {
            return candidate;
        }
    }
    models.join(MODEL_NAMES[0])
}
