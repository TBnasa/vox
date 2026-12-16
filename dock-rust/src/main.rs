// vox dock: Rust GTK4 front end for the vox CLI.
use gtk4 as gtk;

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{
    gdk, glib, Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider,
    DrawingArea, Entry, EventControllerKey, Label, Orientation, Popover, PositionType, Switch,
};

const APP_ID: &str = "dev.vox.Dock";

const YELLOW: &str = "#ffd866";
const GREEN: &str = "#7cf29c";
const RED: &str = "#ff5d5d";
const WHITE: &str = "#f4f6ff";

const CSS: &str = r#"
window.vox-dock { background: transparent; }
.card {
  background-color: rgba(17, 19, 22, 0.68);
  border: 1px solid rgba(74, 80, 89, 0.9);
  border-radius: 6px;
  padding: 0;
  box-shadow: 0 2px 10px 0 rgba(0, 0, 0, 0.45);
  font-family: "Noto Sans Mono";
}
.backdrop {
  background-repeat: no-repeat;
  background-position: right center;
  background-size: contain;
  background-color: transparent;
  min-height: 0;
  min-width: 0;
}
.header-row { padding: 13px 12px 10px 14px; }
.title {
  color: #d8dde4;
  font-family: "Noto Sans Mono";
  font-weight: 700;
  font-size: 15px;
}
.status {
  color: #aab2bc;
  font-family: "Noto Sans Mono";
  font-size: 12px;
}
.status.d-ready { color: #aab2bc; }
.status.d-recording { color: #f0d58a; }
.status.d-busy { color: #c9b6e6; }
.status.d-success { color: #9bd3ae; }
.status.d-error { color: #e08c8c; }
.hints {
  color: #7b838c;
  font-family: "Noto Sans Mono";
  font-size: 10px;
}
.body { padding: 13px 14px 15px 14px; }
entry.input {
  background-color: rgba(10, 12, 14, 0.72);
  background-image: none;
  border: 1px solid #3a4048;
  border-radius: 2px;
  padding: 8px 10px;
  min-height: 28px;
  color: #e6e9ed;
  caret-color: #e6e9ed;
  font-family: "Noto Sans Mono";
  font-size: 15px;
  box-shadow: none;
}
entry.input:focus { border-color: #9aa3ad; }
entry.input:disabled { color: #6c747d; }
entry.input.large { font-size: 17px; }
button.key {
  background-color: rgba(32, 35, 40, 0.82);
  background-image: none;
  border: 1px solid #3a4048;
  border-radius: 2px;
  box-shadow: none;
  padding: 0;
  min-width: 46px;
  min-height: 46px;
}
button.key:hover { background-color: #2a2e34; border-color: #8f98a3; }
button.key.recording { background-color: #96424f; border-color: #e3b1b9; }
button.key:disabled { opacity: 0.5; }
.result {
  color: #e6e9ed;
  font-family: "Noto Sans Mono";
  font-size: 12px;
}
.result.success { color: #9bd3ae; }
.result.error { color: #e08c8c; }
button.gear {
  background-color: transparent;
  background-image: none;
  border: 2px solid transparent;
  border-radius: 2px;
  box-shadow: none;
  padding: 2px;
  min-width: 22px;
  min-height: 22px;
}
button.gear:hover {
  background-color: rgba(255, 255, 255, 0.06);
  border-color: #3a4048;
}

/* settings menu */
popover.settings-menu > contents {
  background-color: #17191d;
  border: 1px solid #3a4048;
  border-radius: 8px;
  box-shadow: 0 8px 24px 0 rgba(0, 0, 0, 0.55);
  padding: 10px 12px;
  color: #e6e9ed;
  font-family: "Noto Sans Mono";
}
.settings-panel { min-width: 230px; }
.settings-heading {
  color: #8f98a3;
  font-family: "Noto Sans Mono";
  font-size: 10px;
  font-weight: 700;
}
.settings-row { padding: 3px 0; }
.settings-label {
  color: #e6e9ed;
  font-family: "Noto Sans Mono";
  font-size: 12px;
}
.settings-value {
  color: #8f98a3;
  font-family: "Noto Sans Mono";
  font-size: 11px;
}
.settings-divider { background-color: #343941; min-height: 1px; margin: 5px 0; }
.settings-button {
  background-color: #202328;
  background-image: none;
  border: 1px solid #3a4048;
  border-radius: 3px;
  box-shadow: none;
  color: #e6e9ed;
  font-family: "Noto Sans Mono";
  font-size: 11px;
  padding: 5px 8px;
  min-height: 0;
}
.settings-button:hover { background-color: #2a2e34; border-color: #8f98a3; }
switch {
  background-color: #2a2e34;
  background-image: none;
  border: 1px solid #3a4048;
  border-radius: 10px;
  box-shadow: none;
  min-width: 34px;
  min-height: 18px;
}
switch:checked { background-color: #3f6b57; border-color: #6fa98c; }
switch > slider {
  background-color: #c2c9d1;
  background-image: none;
  border: none;
  border-radius: 9px;
  box-shadow: none;
  min-width: 14px;
  min-height: 14px;
}
switch:checked > slider { background-color: #eef5f0; }
scale { min-height: 18px; }
scale trough {
  background-color: #2a2e34;
  border: none;
  border-radius: 3px;
  min-height: 4px;
}
scale highlight { background-color: #8f98a3; border-radius: 3px; }
scale slider {
  background-color: #e6e9ed;
  background-image: none;
  border: none;
  border-radius: 6px;
  box-shadow: none;
  min-width: 12px;
  min-height: 12px;
}
"#;

fn color(hex_value: &str) -> (f64, f64, f64) {
    let h = hex_value.trim_start_matches('#');
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64 / 255.0;
    (r, g, b)
}

fn set_rgb(cr: &gtk::cairo::Context, color_name: &str) {
    let (r, g, b) = color(color_name);
    cr.set_source_rgb(r, g, b);
}

fn fill_box(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, color_name: &str) {
    set_rgb(cr, color_name);
    cr.rectangle(x, y, w, h);
    let _ = cr.fill();
}

const MICROPHONE: [&str; 14] = [
    "....####....",
    "...######...",
    "...######...",
    "...######...",
    "...######...",
    "...######...",
    "...######...",
    ".#..####..#.",
    ".##.####.##.",
    "..########..",
    "...######...",
    ".....##.....",
    "...########.",
    "....######..",
];

const STOP: [&str; 12] = [
    "............",
    "............",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "..########..",
    "............",
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    hints: bool,
    listen_on_open: bool,
    large_text: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hints: true,
            listen_on_open: true,
            large_text: false,
        }
    }
}

#[derive(Default)]
struct Visual {
    tick: u32,
    recording: bool,
    status: String,
}

fn status_color(status: &str) -> &'static str {
    match status {
        "error" => RED,
        "success" => GREEN,
        "recording" => YELLOW,
        _ => "#b4bcc6",
    }
}

fn draw_mascot(cr: &gtk::cairo::Context, w: i32, h: i32, status: &str, tick: u32) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    fill_box(cr, cx - 13.0, cy - 13.0, 26.0, 26.0, "#202328");
    fill_box(cr, cx - 13.0, cy - 13.0, 26.0, 1.0, "#3a3f47");
    fill_box(cr, cx - 13.0, cy + 12.0, 26.0, 1.0, "#3a3f47");
    fill_box(cr, cx - 13.0, cy - 13.0, 1.0, 26.0, "#3a3f47");
    fill_box(cr, cx + 12.0, cy - 13.0, 1.0, 26.0, "#3a3f47");
    let inner_color = status_color(status);
    let size = if status == "recording" && (tick / 3).is_multiple_of(2) {
        10.0
    } else {
        8.0
    };
    fill_box(
        cr,
        cx - size / 2.0,
        cy - size / 2.0,
        size,
        size,
        inner_color,
    );
    fill_box(
        cr,
        cx - size / 2.0 + 2.0,
        cy - size / 2.0 + 2.0,
        size - 4.0,
        size - 4.0,
        "#202328",
    );
}

#[derive(Clone, Copy)]
enum RecordingState {
    Idle,
    Recording,
}

fn draw_bars(cr: &gtk::cairo::Context, _w: i32, h: i32, recording: RecordingState, tick: u32) {
    if matches!(recording, RecordingState::Recording) {
        let wave = 0.5 + 0.5 * (tick as f64 * 0.9).sin();
        let size = 2.0 + wave * 6.0;
        fill_box(cr, 2.0, h as f64 - size - 4.0, 2.0, size, "#aab2bc");
        fill_box(
            cr,
            8.0,
            h as f64 - (8.0 - wave * 4.0) - 4.0,
            2.0,
            8.0 - wave * 4.0,
            "#aab2bc",
        );
        fill_box(
            cr,
            14.0,
            h as f64 - (4.0 + wave * 5.0) - 4.0,
            2.0,
            4.0 + wave * 5.0,
            "#aab2bc",
        );
    } else {
        fill_box(cr, 2.0, h as f64 - 6.0, 2.0, 2.0, "#8a929c");
        fill_box(cr, 8.0, h as f64 - 6.0, 2.0, 2.0, "#8a929c");
        fill_box(cr, 14.0, h as f64 - 6.0, 2.0, 2.0, "#8a929c");
    }
}

fn draw_strip(cr: &gtk::cairo::Context, w: i32, h: i32) {
    fill_box(cr, 0.0, h as f64 - 1.0, w as f64, 1.0, "#2a2e33");
}

fn draw_gear(cr: &gtk::cairo::Context, w: i32, h: i32) {
    let (r, g, b) = color("#c2c9d1");
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    cr.set_source_rgb(r, g, b);
    for i in 0..8 {
        if cr.save().is_err() {
            return;
        }
        cr.translate(cx, cy);
        cr.rotate(i as f64 * std::f64::consts::TAU / 8.0);
        cr.rectangle(-1.8, -7.4, 3.6, 3.2);
        let _ = cr.fill();
        let _ = cr.restore();
    }
    cr.set_source_rgb(r, g, b);
    cr.arc(cx, cy, 4.7, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
    set_rgb(cr, "#131518");
    cr.arc(cx, cy, 2.0, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
}

fn draw_microphone(cr: &gtk::cairo::Context, w: i32, h: i32, recording: RecordingState) {
    let is_recording = matches!(recording, RecordingState::Recording);
    let pattern: &[&str] = if is_recording { &STOP } else { &MICROPHONE };
    let unit = 2.0;
    let width = 12.0 * unit;
    let height = pattern.len() as f64 * unit;
    let x0 = (w as f64 - width) / 2.0;
    let y0 = (h as f64 - height) / 2.0;
    let ren = if is_recording { WHITE } else { "#e6e9ed" };
    for (j, line) in pattern.iter().enumerate() {
        for (i, ch) in line.chars().enumerate() {
            if ch == '#' {
                fill_box(
                    cr,
                    x0 + i as f64 * unit,
                    y0 + j as f64 * unit,
                    unit,
                    unit,
                    ren,
                );
            }
        }
    }
}

struct Ui {
    _hold: gtk::gio::ApplicationHoldGuard,
    window: ApplicationWindow,
    entry: Entry,
    status: Label,
    result: Label,
    mic: Button,
    mic_area: DrawingArea,
    mascot_area: DrawingArea,
    bars_area: DrawingArea,
    hints: Label,
    switch_hints: Switch,
    switch_listen: Switch,
    switch_large: Switch,
    popover: Popover,
    settings: Settings,
    visual: Rc<RefCell<Visual>>,
    recording: bool,
    busy: bool,
    history: Rc<RefCell<Vec<String>>>,
    history_index: Rc<RefCell<Option<usize>>>,
    tx: SyncSender<Msg>,
}

enum Msg {
    Start(Option<String>),
    Finish { text: String, error: Option<String> },
    Ask { rc: i32, out: String, err: String },
}

fn send_ui_message(tx: &SyncSender<Msg>, message: Msg) {
    if tx.send(message).is_err() {
        eprintln!("vox-dock: UI message channel is closed");
    }
}

fn pid_path() -> String {
    let xdg = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    format!("{}/vox-dock.pid", xdg)
}

fn settings_path() -> String {
    let base = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        format!("{}/.config", home)
    });
    format!("{}/vox/settings.json", base)
}

fn load_settings() -> Settings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(a: &Settings) {
    let path = settings_path();
    if let Some(folder) = std::path::Path::new(&path).parent() {
        if let Err(error) = std::fs::create_dir_all(folder) {
            eprintln!("vox-dock: could not create settings directory: {error}");
        }
    }
    match serde_json::to_string_pretty(a) {
        Ok(s) => {
            if let Err(error) = std::fs::write(&path, s) {
                eprintln!("vox-dock: could not save settings: {error}");
            }
        }
        Err(error) => eprintln!("vox-dock: could not serialize settings: {error}"),
    }
}

fn backdrop_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        format!("{}/.config", home)
    });
    let path = PathBuf::from(base).join("vox").join("backdrop.png");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

fn cache_dir() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME").unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        format!("{}/.cache", home)
    });
    PathBuf::from(base).join("vox")
}

fn history_path() -> PathBuf {
    cache_dir().join("history.txt")
}

fn load_history() -> Vec<String> {
    let mut items: Vec<String> = std::fs::read_to_string(history_path())
        .map(|text| {
            text.lines()
                .map(|line| line.trim().to_string())
                .filter(|line| !line.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if items.len() > 50 {
        let overflow = items.len() - 50;
        items.drain(0..overflow);
    }
    items
}

fn save_history(history: &[String]) {
    let path = history_path();
    if let Some(folder) = path.parent() {
        if let Err(error) = std::fs::create_dir_all(folder) {
            eprintln!("vox-dock: could not create history directory: {error}");
        }
    }
    if let Err(error) = std::fs::write(&path, history.join("\n")) {
        eprintln!("vox-dock: could not save history: {error}");
    }
}

fn remember_request(history: &Rc<RefCell<Vec<String>>>, text: &str) {
    let clean = text.replace(['\n', '\r'], " ").trim().to_string();
    if clean.is_empty() {
        return;
    }
    let mut items = history.borrow_mut();
    if items.last().map(|last| last == &clean).unwrap_or(false) {
        return;
    }
    items.push(clean);
    if items.len() > 50 {
        let overflow = items.len() - 50;
        items.drain(0..overflow);
    }
    save_history(&items);
}

fn parse_json(stdout: &str) -> Option<serde_json::Value> {
    let s = stdout.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
        return Some(v);
    }
    for (i, ch) in s.char_indices() {
        if ch == '{' {
            let slice = &s[i..];
            if let Some(end) = slice.rfind('}') {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&slice[..=end]) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn run_vox(args: &[&str]) -> (i32, String, String) {
    match Command::new("vox").args(args).output() {
        Ok(output) => (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        ),
        Err(e) => (-1, String::new(), format!("vox failed: {}", e)),
    }
}

fn set_status(ui: &Ui, text: &str, kind: &str) {
    for name in ["ready", "recording", "busy", "success", "error"] {
        ui.status.remove_css_class(&format!("d-{}", name));
    }
    ui.status.add_css_class(&format!("d-{}", kind));
    ui.status.set_text(text);
    ui.visual.borrow_mut().status = kind.to_string();
    if ui.recording {
        ui.mic.add_css_class("recording");
    } else {
        ui.mic.remove_css_class("recording");
    }
    ui.mic_area.queue_draw();
    ui.mascot_area.queue_draw();
    ui.bars_area.queue_draw();
}

fn set_result(ui: &Ui, text: &str, kind: &str) {
    ui.result.set_text(text);
    ui.result.remove_css_class("success");
    ui.result.remove_css_class("error");
    if !kind.is_empty() {
        ui.result.add_css_class(kind);
    }
    ui.result.set_visible(!text.is_empty());
}

fn apply_settings(ui: &Ui) {
    let a = &ui.settings;
    ui.hints.set_visible(a.hints);
    if a.large_text {
        ui.entry.add_css_class("large");
    } else {
        ui.entry.remove_css_class("large");
    }
}

fn start_recording(ui: Rc<RefCell<Ui>>) {
    let tx = {
        let mut u = ui.borrow_mut();
        if u.recording || u.busy {
            return;
        }
        u.recording = true;
        u.visual.borrow_mut().recording = true;
        u.visual.borrow_mut().status = "recording".to_string();
        u.tx.clone()
    };
    {
        let u = ui.borrow();
        set_status(&u, "Listening… speak, press Enter when done", "recording");
        set_result(&u, "", "");
    }
    thread::spawn(move || {
        let (rc, out, err) = run_vox(&["listen", "start", "--json"]);
        let j = parse_json(&out);
        let ok = rc == 0
            && j.as_ref()
                .and_then(|v| v.get("ok"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        let result = if ok {
            Ok(())
        } else {
            let msg = j
                .as_ref()
                .and_then(|v| v.get("error"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| err.trim().to_string());
            Err(if msg.is_empty() {
                "Recording did not start".to_string()
            } else {
                msg
            })
        };
        send_ui_message(&tx, Msg::Start(result.err()));
    });
}

fn cancel_recording(ui: Rc<RefCell<Ui>>) {
    {
        let mut u = ui.borrow_mut();
        if !u.recording {
            return;
        }
        u.recording = false;
        u.visual.borrow_mut().recording = false;
    }
    {
        let u = ui.borrow();
        set_status(&u, "Ready", "ready");
    }
    thread::spawn(move || {
        let _ = run_vox(&["listen", "cancel", "--json"]);
    });
}

fn finish_recording(ui: Rc<RefCell<Ui>>) {
    let tx = {
        let mut u = ui.borrow_mut();
        if !u.recording {
            return;
        }
        u.recording = false;
        u.busy = true;
        u.visual.borrow_mut().recording = false;
        u.entry.set_sensitive(false);
        u.tx.clone()
    };
    {
        let u = ui.borrow();
        set_status(&u, "Transcribing…", "busy");
    }
    thread::spawn(move || {
        let (rc, out, err) = run_vox(&["listen", "stop", "--json"]);
        let j = parse_json(&out);
        let ok = rc == 0
            && j.as_ref()
                .and_then(|v| v.get("ok"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        let text = j
            .as_ref()
            .and_then(|v| v.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let error = if ok && !text.is_empty() {
            None
        } else if let Some(e) = j
            .as_ref()
            .and_then(|v| v.get("error"))
            .and_then(|v| v.as_str())
        {
            Some(e.to_string())
        } else if rc == 4 {
            Some("No speech detected".to_string())
        } else if !err.trim().is_empty() {
            Some(err.trim().chars().take(120).collect())
        } else {
            Some("No speech detected".to_string())
        };
        send_ui_message(&tx, Msg::Finish { text, error });
    });
}

fn gonder(ui: Rc<RefCell<Ui>>, text: String) {
    let tx = {
        let mut u = ui.borrow_mut();
        if u.busy {
            return;
        }
        remember_request(&u.history, &text);
        *u.history_index.borrow_mut() = None;
        u.busy = true;
        u.entry.set_sensitive(false);
        u.tx.clone()
    };
    {
        let u = ui.borrow();
        set_status(&u, "Thinking…", "busy");
    }
    thread::spawn(move || {
        let (rc, out, err) = run_vox(&["ask", "--json", "--", &text]);
        send_ui_message(&tx, Msg::Ask { rc, out, err });
    });
}

fn handle_msg(ui: Rc<RefCell<Ui>>, msg: Msg) {
    match msg {
        Msg::Start(result) => {
            let mut u = ui.borrow_mut();
            match result {
                Some(h) => {
                    u.recording = false;
                    u.visual.borrow_mut().recording = false;
                    set_status(&u, "Ready", "error");
                    set_result(&u, &h, "error");
                }
                None => {
                    u.mic.add_css_class("recording");
                    u.mic_area.queue_draw();
                }
            }
        }
        Msg::Finish { text, error } => {
            {
                let mut u = ui.borrow_mut();
                u.busy = false;
                u.entry.set_sensitive(true);
            }
            if !text.is_empty() {
                {
                    let u = ui.borrow();
                    u.entry.set_text(&text);
                    set_status(&u, "Got it", "success");
                }
                gonder(ui.clone(), text);
            } else {
                let u = ui.borrow();
                u.entry.grab_focus();
                if let Some(h) = error {
                    set_status(&u, "Ready", "error");
                    set_result(&u, &h, "error");
                } else {
                    set_status(&u, "Ready", "ready");
                }
            }
        }
        Msg::Ask { rc, out, err } => {
            {
                let mut u = ui.borrow_mut();
                u.busy = false;
                u.entry.set_sensitive(true);
                u.entry.grab_focus();
            }
            let u = ui.borrow();
            match parse_json(&out) {
                Some(v) => {
                    if let Some(error) = v.get("error").and_then(|x| x.as_str()) {
                        set_status(&u, "Stuck", "error");
                        set_result(&u, error, "error");
                        return;
                    }
                    let action = v.get("action").and_then(|x| x.as_str()).unwrap_or("none");
                    if action == "multi" {
                        if let Some(steps) = v.get("steps").and_then(|x| x.as_array()) {
                            let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(true);
                            let mut pieces = Vec::new();
                            for step in steps {
                                let name = step
                                    .get("action")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("none");
                                let mut piece = name.to_string();
                                if let Some(args) = step.get("args").and_then(|x| x.as_object()) {
                                    if !args.is_empty() {
                                        let parts: Vec<String> = args
                                            .iter()
                                            .map(|(k, val)| {
                                                let s = match val {
                                                    serde_json::Value::String(text) => text.clone(),
                                                    other => other.to_string(),
                                                };
                                                format!("{}={}", k, s)
                                            })
                                            .collect();
                                        piece.push(' ');
                                        piece.push_str(&parts.join(" "));
                                    }
                                }
                                let failed = step.get("ok").and_then(|x| x.as_bool())
                                    == Some(false)
                                    || step.get("error").is_some();
                                if failed {
                                    piece.push('!');
                                }
                                pieces.push(piece);
                            }
                            let line = format!("> multi: {}", pieces.join(" -> "));
                            if ok {
                                set_status(&u, "Done", "success");
                                set_result(&u, &line, "success");
                            } else {
                                set_status(&u, "Action failed", "error");
                                set_result(&u, &line, "error");
                            }
                            return;
                        }
                    }
                    if action == "none" || action.is_empty() {
                        set_status(&u, "Ready", "ready");
                        set_result(&u, "> no matching action for this", "");
                        return;
                    }
                    let empty = serde_json::Map::new();
                    let args = v.get("args").and_then(|x| x.as_object()).unwrap_or(&empty);
                    let suffix = if args.is_empty() {
                        String::new()
                    } else {
                        let parts: Vec<String> = args
                            .iter()
                            .map(|(k, val)| {
                                let s = match val {
                                    serde_json::Value::String(text) => text.clone(),
                                    other => other.to_string(),
                                };
                                format!("{}={}", k, s)
                            })
                            .collect();
                        format!(" {}", parts.join(" "))
                    };
                    let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(true);
                    let detail = v
                        .get("output")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if ok {
                        set_status(&u, "Done", "success");
                        let mut line = format!("> {}{}", action, suffix);
                        if !detail.is_empty() {
                            line.push_str(&format!(
                                "  ·  {}",
                                detail.chars().take(80).collect::<String>()
                            ));
                        }
                        set_result(&u, &line, "success");
                    } else {
                        set_status(&u, "Action failed", "error");
                        let error_text = v
                            .get("output")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string())
                            .or_else(|| v.get("rc").map(|x| x.to_string()))
                            .unwrap_or_default();
                        set_result(
                            &u,
                            &format!(
                                "! {}{}: {}",
                                action,
                                suffix,
                                error_text.chars().take(120).collect::<String>()
                            ),
                            "error",
                        );
                    }
                }
                None => {
                    let error = if !err.trim().is_empty() {
                        err.trim().chars().take(160).collect::<String>()
                    } else if rc != 0 {
                        format!("vox exit code {}", rc)
                    } else {
                        "vox did not run".to_string()
                    };
                    set_status(&u, "Stuck", "error");
                    set_result(&u, &error, "error");
                }
            }
        }
    }
}

fn settings_row(label: &str, control: &impl IsA<gtk::Widget>) -> GtkBox {
    let line = GtkBox::new(Orientation::Horizontal, 8);
    line.add_css_class("settings-row");
    let l = Label::new(Some(label));
    l.add_css_class("settings-label");
    l.set_xalign(0.0);
    l.set_hexpand(true);
    line.append(&l);
    line.append(control);
    line
}

fn build_ui(app: &Application) {
    let hold = app.hold();
    let provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        provider.load_from_data(CSS);
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let settings = load_settings();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("vox-dock")
        .decorated(false)
        .resizable(false)
        .build();
    window.set_size_request(780, -1);
    window.add_css_class("vox-dock");

    let outer = GtkBox::new(Orientation::Vertical, 0);
    outer.set_margin_top(14);
    outer.set_margin_bottom(18);
    outer.set_margin_start(14);
    outer.set_margin_end(22);
    window.set_child(Some(&outer));

    let card_box = GtkBox::new(Orientation::Vertical, 0);
    card_box.add_css_class("card");
    card_box.set_overflow(gtk::Overflow::Hidden);
    outer.append(&card_box);

    let card = gtk::Overlay::new();
    card.set_hexpand(true);
    card.set_vexpand(true);
    card_box.append(&card);

    let backdrop = GtkBox::new(Orientation::Horizontal, 0);
    backdrop.add_css_class("backdrop");
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);
    backdrop.set_opacity(0.70);
    if let Some(path) = backdrop_path() {
        let image_css = CssProvider::new();
        let url = format!(
            ".backdrop {{ background-image: url(\"file://{}\") ; }}",
            path.to_string_lossy()
        );
        image_css.load_from_data(&url);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &image_css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }
    }
    card.set_child(Some(&backdrop));

    let content = GtkBox::new(Orientation::Vertical, 0);

    let (tx, rx) = mpsc::sync_channel::<Msg>(32);

    let visual = Rc::new(RefCell::new(Visual {
        tick: 0,
        recording: false,
        status: "ready".to_string(),
    }));

    let strip = DrawingArea::new();
    strip.set_content_height(8);
    strip.set_hexpand(true);
    strip.set_draw_func(|_area, cr, w, h| draw_strip(cr, w, h));
    content.append(&strip);

    let top_row = GtkBox::new(Orientation::Horizontal, 8);
    top_row.add_css_class("header-row");

    let mascot_area = DrawingArea::new();
    mascot_area.set_content_width(34);
    mascot_area.set_content_height(32);
    let v_m = visual.clone();
    mascot_area.set_draw_func(move |_area, cr, w, h| {
        let v = v_m.borrow();
        draw_mascot(cr, w, h, &v.status, v.tick);
    });

    let title = Label::new(Some("vox"));
    title.add_css_class("title");

    let status = Label::new(Some("Ready"));
    status.add_css_class("status");
    status.add_css_class("d-ready");
    status.set_xalign(0.0);

    let bars_area = DrawingArea::new();
    bars_area.set_content_width(38);
    bars_area.set_content_height(18);
    let v_e = visual.clone();
    bars_area.set_draw_func(move |_area, cr, w, h| {
        let v = v_e.borrow();
        let state = if v.recording {
            RecordingState::Recording
        } else {
            RecordingState::Idle
        };
        draw_bars(cr, w, h, state, v.tick);
    });

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let hints = Label::new(Some("ENTER: SEND  ↑↓: HISTORY  ESC: CLOSE"));
    hints.add_css_class("hints");
    hints.set_visible(settings.hints);

    let gear = Button::new();
    gear.add_css_class("gear");
    gear.set_tooltip_text(Some("Settings"));
    let gear_area = DrawingArea::new();
    gear_area.set_content_width(18);
    gear_area.set_content_height(18);
    gear_area.set_draw_func(|_area, cr, w, h| draw_gear(cr, w, h));
    gear.set_child(Some(&gear_area));

    top_row.append(&mascot_area);
    top_row.append(&title);
    top_row.append(&status);
    top_row.append(&bars_area);
    top_row.append(&spacer);
    top_row.append(&hints);
    top_row.append(&gear);
    content.append(&top_row);

    let body = GtkBox::new(Orientation::Vertical, 8);
    body.add_css_class("body");
    content.append(&body);

    let input_row = GtkBox::new(Orientation::Horizontal, 8);
    let input = Entry::new();
    input.set_hexpand(true);
    input.set_placeholder_text(Some("Speak or type: set volume to 30, open youtube…"));
    input.add_css_class("input");

    let mic = Button::new();
    mic.add_css_class("key");
    mic.set_tooltip_text(Some("Start / stop listening"));
    let mic_area = DrawingArea::new();
    mic_area.set_content_width(28);
    mic_area.set_content_height(34);
    let v_mic = visual.clone();
    mic_area.set_draw_func(move |_area, cr, w, h| {
        let v = v_mic.borrow();
        let state = if v.recording {
            RecordingState::Recording
        } else {
            RecordingState::Idle
        };
        draw_microphone(cr, w, h, state);
    });
    mic.set_child(Some(&mic_area));

    input_row.append(&input);
    input_row.append(&mic);
    body.append(&input_row);

    let result = Label::new(Some(""));
    result.add_css_class("result");
    result.set_xalign(0.0);
    result.set_wrap(true);
    result.set_visible(false);
    body.append(&result);
    content.set_halign(Align::Fill);
    content.set_valign(Align::Fill);
    card.add_overlay(&content);
    card.set_measure_overlay(&content, true);

    // settings popover
    let switch_hints = Switch::new();
    switch_hints.set_active(settings.hints);
    switch_hints.set_valign(Align::Center);
    switch_hints.add_css_class("settings-switch");
    let switch_listen = Switch::new();
    switch_listen.set_active(settings.listen_on_open);
    switch_listen.set_valign(Align::Center);
    switch_listen.add_css_class("settings-switch");
    let switch_large = Switch::new();
    switch_large.set_active(settings.large_text);
    switch_large.set_valign(Align::Center);
    switch_large.add_css_class("settings-switch");

    let popover = Popover::new();
    popover.add_css_class("settings-menu");
    popover.set_has_arrow(true);
    popover.set_position(PositionType::Bottom);
    popover.set_parent(&gear);

    let panel = GtkBox::new(Orientation::Vertical, 4);
    panel.add_css_class("settings-panel");
    let menu_title = Label::new(Some("SETTINGS"));
    menu_title.add_css_class("settings-heading");
    menu_title.set_xalign(0.0);
    panel.append(&menu_title);
    panel.append(&settings_row("Show hints", &switch_hints));
    panel.append(&settings_row("Listen on open", &switch_listen));
    panel.append(&settings_row("Large input text", &switch_large));

    let divider = GtkBox::new(Orientation::Vertical, 0);
    divider.add_css_class("settings-divider");
    panel.append(&divider);

    let clear_history_button = Button::with_label("Clear history");
    clear_history_button.add_css_class("settings-button");
    panel.append(&clear_history_button);
    let reset_button = Button::with_label("Reset settings");
    reset_button.add_css_class("settings-button");
    panel.append(&reset_button);
    let hide_button = Button::with_label("Hide dock");
    hide_button.add_css_class("settings-button");
    panel.append(&hide_button);
    let footer_label = Label::new(Some("vox dock · Rust"));
    footer_label.add_css_class("settings-value");
    footer_label.set_xalign(0.5);
    panel.append(&footer_label);
    popover.set_child(Some(&panel));

    let history = Rc::new(RefCell::new(load_history()));
    let history_index = Rc::new(RefCell::new(None));
    let ui = Rc::new(RefCell::new(Ui {
        _hold: hold,
        window: window.clone(),
        entry: input.clone(),
        status: status.clone(),
        result: result.clone(),
        mic: mic.clone(),
        mic_area: mic_area.clone(),
        mascot_area: mascot_area.clone(),
        bars_area: bars_area.clone(),
        hints: hints.clone(),
        switch_hints: switch_hints.clone(),
        switch_listen: switch_listen.clone(),
        switch_large: switch_large.clone(),
        popover: popover.clone(),
        settings: settings.clone(),
        visual: visual.clone(),
        recording: false,
        busy: false,
        history: history.clone(),
        history_index: history_index.clone(),
        tx,
    }));
    apply_settings(&ui.borrow());

    {
        let ui_a = ui.clone();
        switch_hints.connect_active_notify(move |s| {
            let active = s.is_active();
            let mut u = ui_a.borrow_mut();
            if u.settings.hints == active {
                return;
            }
            u.settings.hints = active;
            apply_settings(&u);
            save_settings(&u.settings);
        });
    }
    {
        let ui_a = ui.clone();
        switch_listen.connect_active_notify(move |s| {
            let active = s.is_active();
            let mut u = ui_a.borrow_mut();
            if u.settings.listen_on_open == active {
                return;
            }
            u.settings.listen_on_open = active;
            save_settings(&u.settings);
        });
    }
    {
        let ui_a = ui.clone();
        switch_large.connect_active_notify(move |s| {
            let active = s.is_active();
            let mut u = ui_a.borrow_mut();
            if u.settings.large_text == active {
                return;
            }
            u.settings.large_text = active;
            apply_settings(&u);
            save_settings(&u.settings);
        });
    }
    {
        let ui_ch = ui.clone();
        let history_ch = history.clone();
        clear_history_button.connect_clicked(move |_| {
            history_ch.borrow_mut().clear();
            save_history(&[]);
            let u = ui_ch.borrow();
            *u.history_index.borrow_mut() = None;
            set_status(&u, "History cleared", "success");
        });
    }
    {
        let ui_r = ui.clone();
        reset_button.connect_clicked(move |_| {
            let (sw_i, sw_d, sw_b) = {
                let u = ui_r.borrow();
                (
                    u.switch_hints.clone(),
                    u.switch_listen.clone(),
                    u.switch_large.clone(),
                )
            };
            let d = Settings::default();
            sw_i.set_active(d.hints);
            sw_d.set_active(d.listen_on_open);
            sw_b.set_active(d.large_text);
            let mut u = ui_r.borrow_mut();
            u.settings = d;
            apply_settings(&u);
            save_settings(&u.settings);
        });
    }
    {
        let ui_g = ui.clone();
        hide_button.connect_clicked(move |_| {
            let recording = {
                let u = ui_g.borrow();
                u.recording
            };
            if recording {
                cancel_recording(ui_g.clone());
            }
            {
                let u = ui_g.borrow();
                u.popover.popdown();
                u.window.set_visible(false);
            }
        });
    }

    {
        let ui_g = ui.clone();
        input.connect_activate(move |g| {
            let text = g.text().trim().to_string();
            let (recording, busy) = {
                let u = ui_g.borrow();
                (u.recording, u.busy)
            };
            if recording {
                finish_recording(ui_g.clone());
            } else if !busy {
                if !text.is_empty() {
                    gonder(ui_g.clone(), text);
                } else {
                    start_recording(ui_g.clone());
                }
            }
        });
    }

    {
        let ui_h = ui.clone();
        let history_keys = EventControllerKey::new();
        history_keys.connect_key_pressed(move |_controller, key, _code, _status| {
            if key != gdk::Key::Up && key != gdk::Key::Down {
                return glib::Propagation::Proceed;
            }
            let action = {
                let u = ui_h.borrow();
                if u.popover.is_visible() {
                    return glib::Propagation::Proceed;
                }
                let items = u.history.borrow();
                if items.is_empty() {
                    return glib::Propagation::Proceed;
                }
                let mut index = u.history_index.borrow_mut();
                if key == gdk::Key::Up {
                    let next = match *index {
                        None => items.len().saturating_sub(1),
                        Some(0) => 0,
                        Some(i) => i - 1,
                    };
                    *index = Some(next);
                    Some(items[next].clone())
                } else {
                    match *index {
                        None => None,
                        Some(i) if i + 1 < items.len() => {
                            *index = Some(i + 1);
                            Some(items[i + 1].clone())
                        }
                        Some(_) => {
                            *index = None;
                            Some(String::new())
                        }
                    }
                }
            };
            if let Some(text) = action {
                let u = ui_h.borrow();
                u.entry.set_text(&text);
                u.entry.set_position(-1);
            }
            glib::Propagation::Stop
        });
        input.add_controller(history_keys);
    }

    {
        let ui_m = ui.clone();
        mic.connect_clicked(move |_| {
            let (recording, busy) = {
                let u = ui_m.borrow();
                (u.recording, u.busy)
            };
            if recording {
                finish_recording(ui_m.clone());
            } else if !busy {
                start_recording(ui_m.clone());
            }
        });
    }

    {
        let ui_p = ui.clone();
        gear.connect_clicked(move |_| {
            let u = ui_p.borrow();
            if u.popover.is_visible() {
                u.popover.popdown();
            } else {
                u.popover.popup();
            }
        });
    }

    let keys = EventControllerKey::new();
    {
        let ui_k = ui.clone();
        let app_k = app.clone();
        keys.connect_key_pressed(move |_controller, key, _code, _status| {
            if key == gdk::Key::Escape {
                let popover_open = {
                    let u = ui_k.borrow();
                    u.popover.is_visible()
                };
                if popover_open {
                    let u = ui_k.borrow();
                    u.popover.popdown();
                    return glib::Propagation::Stop;
                }
                let recording = {
                    let u = ui_k.borrow();
                    u.recording
                };
                if recording {
                    cancel_recording(ui_k.clone());
                } else if let Some(window) = app_k.active_window() {
                    window.set_visible(false);
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(keys);

    {
        let ui_c = ui.clone();
        let app_c = app.clone();
        window.connect_close_request(move |_| {
            let recording = {
                let u = ui_c.borrow();
                u.recording
            };
            if recording {
                cancel_recording(ui_c.clone());
            }
            app_c.quit();
            glib::Propagation::Proceed
        });
    }

    if let Err(error) = std::fs::write(pid_path(), std::process::id().to_string()) {
        eprintln!("vox-dock: could not write pid file: {error}");
    }

    let usr1 = Arc::new(AtomicBool::new(false));
    let term = Arc::new(AtomicBool::new(false));
    if let Err(error) = signal_hook::flag::register(signal_hook::consts::SIGUSR1, usr1.clone()) {
        eprintln!("vox-dock: could not register SIGUSR1 handler: {error}");
    }
    if let Err(error) = signal_hook::flag::register(signal_hook::consts::SIGTERM, term.clone()) {
        eprintln!("vox-dock: could not register SIGTERM handler: {error}");
    }
    {
        let ui_p = ui.clone();
        let app_p = app.clone();
        let rx_p = rx;
        let usr1_p = usr1.clone();
        let term_p = term.clone();
        glib::timeout_add_local(Duration::from_millis(50), move || {
            while let Ok(m) = rx_p.try_recv() {
                handle_msg(ui_p.clone(), m);
            }
            if term_p.swap(false, Ordering::SeqCst) {
                app_p.quit();
                return glib::ControlFlow::Break;
            }
            if usr1_p.swap(false, Ordering::SeqCst) {
                let (visible, recording, busy) = {
                    let u = ui_p.borrow();
                    (u.window.is_visible(), u.recording, u.busy)
                };
                if visible {
                    if recording {
                        finish_recording(ui_p.clone());
                    } else if !busy {
                        ui_p.borrow().window.set_visible(false);
                    }
                } else {
                    {
                        let u = ui_p.borrow();
                        u.window.set_visible(true);
                        u.window.present();
                        u.entry.grab_focus();
                    }
                    let auto_listen = {
                        let u = ui_p.borrow();
                        u.settings.listen_on_open
                    };
                    if auto_listen && !busy {
                        start_recording(ui_p.clone());
                    } else {
                        let u = ui_p.borrow();
                        set_status(&u, "Ready", "ready");
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    {
        let v_t = visual.clone();
        let ui_t = ui.clone();
        glib::timeout_add_local(Duration::from_millis(130), move || {
            let u = ui_t.borrow();
            if u.window.is_visible() {
                {
                    let mut v = v_t.borrow_mut();
                    v.tick = v.tick.wrapping_add(1);
                }
                u.mascot_area.queue_draw();
                u.bars_area.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }

    window.set_visible(true);
    window.present();
    input.grab_focus();
    let auto_listen = {
        let u = ui.borrow();
        u.settings.listen_on_open
    };
    if auto_listen {
        start_recording(ui.clone());
    }
}

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
