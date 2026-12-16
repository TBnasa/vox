<div align="center">

<img src="assets/logo.png" alt="Vox" width="860">

**One small local model. One JSON action. One validated command.**

Type or speak a request. A 1.1 GB local model chooses a single JSON action; Vox
validates it and runs the local command configured for that action. No cloud,
no API keys, no shell strings.

[Why Vox?](#why-vox) · [Install](#install) · [Model](#model-and-dictation-setup) · [Usage](#usage) · [Actions](#actions) · [Dock](#dock) · [Design](#design)

<br>

[![Model](https://img.shields.io/badge/model-Q4__K__M_1.1_GB-ff6ac1?style=flat-square&labelColor=1b2133)](https://huggingface.co/TBnasa123/vox-model)
[![Hugging Face](https://img.shields.io/badge/huggingface-vox--model-ffd866?style=flat-square&labelColor=1b2133)](https://huggingface.co/TBnasa123/vox-model)
[![Release](https://img.shields.io/github/v/release/TBnasa/vox?style=flat-square&color=5de4ff&labelColor=1b2133&label=release)](https://github.com/TBnasa/vox/releases)
[![Rust dock](https://img.shields.io/badge/dock-Rust_GTK4-b07cff?style=flat-square&labelColor=1b2133)](#dock)
[![License](https://img.shields.io/badge/license-MIT-7cf29c?style=flat-square&labelColor=1b2133)](LICENSE)

</div>

## Why Vox?

Desktop automation usually splits into two bad options: cloud voice assistants
that want an account and a network connection, or LLM agents that execute
arbitrary commands. Vox is the small local layer in between.

| Without Vox | With Vox |
| --- | --- |
| Voice control means a cloud assistant, an account, and a network round trip. | Local `whisper.cpp` transcription and a local Q4\_K\_M decision model keep requests on the machine. |
| An LLM shell agent invents commands and runs them with a shell string. | The model returns JSON only. Vox checks the action name, validates parameters, and executes an argv list from a JSON action file. |
| Each desktop task becomes another hotkey or another script. | One text or voice entry point for volume, media, apps, windows, workspaces, brightness, power, clipboard, timers, notes, and search. |
| Changing the model breaks the automation around it. | The action contract is stable English JSON and is exported by `vox --list`; adding an action does not retrain the model. |
| A useful local model is too large for a background utility. | The decision model is 1.1 GB, runs through `llama-server` on demand, and sleeps after 300 seconds idle. |
| The UI is a terminal wrapper with no place to type or dictate. | A native Rust GTK4 dock sits at the bottom of the screen with text input, voice capture, history, and a plain theme. |

```json
{"action": "volume", "args": {"level": 30}}
```

The model does not run shell commands. It only chooses an action; the
implementation of each action is a JSON file on the local machine.

## Install

Requirements: Linux, Rust and Cargo for building, and `llama-server` for the
local decision model (`VOX_MODEL_BIN` can point to a custom binary).

```sh
git clone https://github.com/TBnasa/vox.git
cd vox
./install.sh
vox model install
vox ask "set volume to 30"
```

The default prefix is `~/.local` (XDG standard):

- `~/.local/bin/vox` command launcher
- `~/.local/share/vox/vox` native Rust CLI binary
- `~/.local/share/vox/vox-dock` native dock binary
- `~/.local/share/vox/actions/` default action definitions
- `~/.local/share/vox/scripts/` helper scripts

Use `./install.sh --prefix /usr/local` for a system-wide installation. The
installer copies application files only; it never removes runtime data. Remove
the application files with `./uninstall.sh` (configuration and model data are
kept). The installer copies `scripts/install-model.sh`; it does not download the
model automatically.

## Model and dictation setup

The decision model runs through a local `llama-server`. Download the Q4\_K\_M
model from [TBnasa123/vox-model](https://huggingface.co/TBnasa123/vox-model)
(about 1.1 GB):

```sh
vox model install
```

`vox model install` runs `scripts/install-model.sh`, verifies the checksum and
stores the file in the user data directory. `vox model status` shows the path,
size and server state; `vox model path` prints the path.

- The GGUF file is stored at
  `~/.local/share/vox/models/LFM3-1.7B-vox-q4_k_m.gguf`, or set
  `VOX_MODEL_GGUF` to a custom path. The CLI also finds
  `LFM3-1.7B-vox-Q4_K_M.gguf`, `LFM3-1.7B-vox-Q4_K_M-imat.gguf` and
  `LFM3-1.7B-vox-bf16.gguf` when present.
- Make `llama-server` available on `PATH`, or set `VOX_MODEL_BIN`.
- The CLI starts the server on demand and stops it after 300 seconds idle.

Dictation uses a local `whisper.cpp` engine and model:

```sh
~/.local/share/vox/scripts/install-whisper.sh
```

Assets are installed under `~/.local/share/vox/whisper/` (engine source,
binary and model). Override the paths with `VOX_STT_BIN`, `VOX_STT_MODEL`,
`VOX_STT_LANG`, `VOX_STT_RMS` and `VOX_STT_SOURCE`.

## Usage

```sh
vox --list                             list actions as JSON
vox help                               list actions and parameters
vox --doctor                           check action runners and speech assets
vox volume 30                          run an action
vox volume --level=30                  named parameter
vox volume 30 --dry-run                print the command without running it
vox call '{"action":"lock"}'           run a JSON decision
vox ask "set volume to 30"             ask the model and run the action
vox ask --json "set volume to 30"      machine-readable output
vox listen start                       start recording
vox listen stop --json                 stop and transcribe
vox listen cancel                      cancel recording
vox listen status                      show recording state
vox dock                               open or toggle the dictation dock
vox model status                       show model and server status
vox model install                      download the Q4_K_M model
vox model path                         print the model path
```

`vox browse` accepts a URL or a search phrase. Bare domains become `https://`,
local addresses such as `localhost:3000` become `http://`, and other text is
sent to a web search. Only `http` and `https` URLs are accepted.

`vox open` accepts an `app` name and an optional `count` (1 to 10).

### Multiple commands

Several commands in one request are split on `.`, `;`, `!`, `?`, sequence
words such as `then` or `after that`, and `and` when both sides contain an
action word. Each part is sent to the model and executed in order.

```sh
vox ask --dry-run --json "Turn the theme dark and mute the volume. Then open YouTube."
vox ask --dry-run --json "set brightness to 40 and open 2 terminals"
```

Multi-part JSON output has `action: "multi"` and a `steps` array. Each step
contains `text`, `action`, `args`, `command`, `rc`, and `output` or `error`.
A failing step makes the overall `ok` false, and later steps still run.

## Actions

An action is a JSON file in `actions/`. User files in
`~/.config/vox/actions/` override repository actions with the same name.

```json
{
  "name": "volume",
  "description": "Sets the volume level (0-100)",
  "params": {"level": {"type": "int", "min": 0, "max": 100}},
  "run": [["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "{level}%"]]
}
```

- `params`: `int`, `string`, `path`, `url`, `bool`; supports `min`, `max`,
  `values`, `default` and `required`.
- `run`: tried in order; the first applicable entry runs. `exec` is an argv
  list, never a shell string. An object may include `if`, `exec` and `repeat`.
- `if`: `command:<name>`, `env:KEY=VAL`, `file:<path>`. `check` gates an action
  by a parameter, for example `"check": "command:{app}"`.
- `{repo}` expands to the application directory; `{name}` expands to a
  parameter value.
- `--dry-run` prints the command for the selected runner.

The repository ships portable actions based on common command-line tools.
Machine-specific actions belong in `~/.config/vox/actions/`.

## Dock

<img src="assets/dock.png" alt="Vox dock" width="860">

The floating dock is a native Rust GTK4 application in `dock-rust/`.

- Frameless card at the bottom of the screen, fixed width 780 pixels.
- One plain theme, optional backdrop image at `~/.config/vox/backdrop.png`.
- Gear button opens the settings popover: Show hints, Listen on open, Large
  input text, Clear history, Reset settings, Hide dock.
- Settings are stored in `~/.config/vox/settings.json`.
- Typing and pressing Enter sends a request; an empty Enter starts recording.
- Up and Down recall recent requests from `~/.cache/vox/history.txt` (last 50).
- Multi-step decisions show their action chain in the result line.
- One instance only: `$XDG_RUNTIME_DIR/vox-dock.pid`.
- Window class: `dev.vox.Dock`.

Build from source:

```sh
cargo build --manifest-path dock-rust/Cargo.toml --release
```

## Design

The model sees a stable English action contract and accepts requests in Turkish
or English. Local command choices stay inside action files, and `run` uses argv
lists instead of shell evaluation. `vox --list` exports the contract as JSON,
so adding an action does not require changing the model.

## License

MIT
