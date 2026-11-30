<div align="center">

<svg width="80" height="80" viewBox="0 0 48 48" fill="#1B5E63">
  <rect x="6"  y="16" width="8" height="16" rx="4" />
  <rect x="20" y="8"  width="8" height="32" rx="4" />
  <rect x="34" y="16" width="8" height="16" rx="4" />
</svg>

# *Jot*

**Hold a key. Speak. Release. Text appears.**

Local-first voice dictation for Windows. Whisper runs on your PC. Your voice never leaves it.

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-1B5E63?style=flat-square)](LICENSE)
[![Windows](https://img.shields.io/badge/Windows-10%2F11-1B5E63?style=flat-square)](#install)
[![Rust](https://img.shields.io/badge/Rust-1.78%2B-1B5E63?style=flat-square)](#build-from-source)
[![Tests](https://img.shields.io/badge/tests-45_passing-1B5E63?style=flat-square)](#tests)

[Download](#install) · [Features](#features) · [How it works](#how-it-works) · [Build from source](#build-from-source) · [Contributing](CONTRIBUTING.md)

![Jot in action](docs/demo.gif)

</div>

---

## What Jot is

Jot is a local-first voice dictation tool for Windows. You press a hotkey, speak, release, and your words are transcribed by [whisper.cpp](https://github.com/ggerganov/whisper.cpp) running directly on your PC — then typed into whatever app your cursor was in. Notepad, VS Code, Gmail, Slack, your terminal — anywhere a cursor blinks.

No cloud. No account. No telemetry. No $15/month subscription. The only network call Jot ever makes is a one-time Whisper model download, which it SHA-256 verifies before loading.

This is the open-source, offline alternative to tools like [Wispr Flow](https://wisprflow.ai) and [SuperWhisper](https://superwhisper.com) — designed for people who want speech-to-text without their speech going to someone else's server.

## Why this exists

The major voice dictation tools in 2026 all follow the same pattern: your microphone captures audio, that audio is sent to a cloud server with a GPU, their model transcribes it, and the text comes back. This works well — but it means your voice is on their server, you need an internet connection, and you're paying $10–15 per month.

Jot flips that. Whisper runs on your laptop. The polish model runs on your laptop. The entire pipeline happens between your microphone and your focused window, never touching a network.

Trade-off: transcription speed depends on your hardware, not a data center. On a modern laptop, dictation is near-instant. On older machines, there's a brief wait. We think that trade-off is worth it for the people who need it — anyone handling confidential work (legal, medical, financial), anyone without reliable internet, anyone who dislikes the idea of their voice sitting on a server they don't control.

## Features

- **Voice dictation** — Hold F8 (or F9/F10/F2/CapsLock, configurable), speak, release. Text lands wherever your cursor was.
- **Dictionary** — Teach Jot your team's unusual spellings. "Super base" → `Supabase`. Case-preserving, longest-match-first.
- **Snippets** — Say *"insert email signature"* and a saved block of text gets expanded in place.
- **Transforms** — After a dictation, say *"make that formal"* or *"fix grammar"* and the text is rewritten in place via a local LLM.
- **Context-aware mode** — Jot detects whether you're in VS Code, a terminal, or a normal app and formats punctuation + capitalization accordingly.
- **Meeting transcription** — Long-form chunked transcription with a markdown file per meeting, stored locally. No cloud, no diarization (yet), mic-only (system audio loopback planned).
- **Fast Mode** — Skip the LLM polish stage to get sub-200ms release-to-text.
- **Per-app style profiles** — Different tones in different apps. Casual in Slack, formal in Outlook.
- **Local LLM polish** — Bundled `llama-server` optionally cleans up filler words and smooths prose before paste. 2-second hard timeout — never blocks delivery.
- **Streaming partials** — See your transcript as a ghost line above the HUD pill while you speak.
- **SHA-verified model downloads** — Every model download is hash-checked before loading. Non-negotiable.
- **Privacy audit** — A test in CI fails the build if any `.wav` is left behind in the scratch directory after a dictation.

## Install

> **Note:** The installer is currently unsigned. Windows SmartScreen will show a warning when you run it. Click **"More info"** then **"Run anyway."** A signed installer is on the roadmap.

### Latest release

1. Go to [Releases](https://github.com/sadlife35/jot/releases/latest)
2. Download `Jot_0.1.0_x64-setup.exe` (~30 MB)
3. Run it. Click through SmartScreen.
4. Launch Jot from the Start menu. Onboarding walks you through choosing a model.

### What you'll need

- Windows 10 (build 19041+) or Windows 11
- ~500 MB disk space for the small Whisper model (more for larger ones)
- A microphone
- Optionally: an NVIDIA GPU with CUDA 12.x for faster inference (CPU works fine on modern laptops)

## How it works

```
┌─────────────┐    ┌─────────────┐    ┌──────────────┐    ┌───────────┐
│   You hold  │ →  │  Jot records│ →  │ whisper.cpp  │ →  │ Your text │
│  F8 + speak │    │ to a buffer │    │   transcribes│    │   lands in│
│             │    │   in RAM    │    │   on your PC │    │   the app │
└─────────────┘    └─────────────┘    └──────────────┘    └───────────┘
                                             ↓
                                    ┌──────────────────┐
                                    │  Local LLM polish│
                                    │  (optional, fast │
                                    │   mode skips it) │
                                    └──────────────────┘
```

A short `.wav` is written to your system temp directory so whisper can decode it, then **deleted immediately** when transcription returns. Nothing persists. A privacy test in CI verifies this on every build.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full state machine and orchestration details.

## Configuration

Settings live in `%APPDATA%\com.promptloom.desktop\settings.json`. Most options are editable in the Settings window — direct file edits also work.

Common configurations:

- **Hotkey**: Settings → Dictation → Hotkey. Pick from `F2`, `F8`, `F9`, `F10`, or `CapsLock`.
- **Model**: Settings → Model. Pick a Whisper model, download it (SHA-verified), switch at any time.
- **Fast Mode**: Settings → Fast Mode toggle. Skips LLM polish for ~500–2000ms faster dictation.
- **Dictionary**: Dictionary page. Add any number of spelling corrections. Lives in `terms.yml` (your project folder or app data).
- **Transforms**: Transforms page. Toggle whether *"make that formal"*-style mid-dictation commands are detected.

## Privacy

Jot's privacy guarantees are specific and testable:

| Claim | How we enforce it |
|---|---|
| No audio leaves your PC | Whisper runs locally. Zero outbound network calls after model install. |
| No transcripts retained | Deliberate design. Dictations are not logged, not stored, not telemetered. |
| No accounts, no telemetry, no crash reports | No analytics SDK, no sentry, no PostHog, nothing. Not even anonymized. |
| `.wav` files auto-deleted | A CI test (`cargo run -p promptloom-bench`) fails the build if any residue remains after transcription. |

The only files Jot writes to disk:
- A short `.wav` for the current dictation (deleted immediately after transcription)
- `settings.json` (your preferences)
- `terms.yml` (your dictionary)
- `snippets.yml` (your snippets, if you have any)
- `meetings/*.md` (if you've recorded any with Notetaker — you can delete these anytime)

If you want to verify the privacy claim yourself, the relevant code is in [`crates/asr/src/whisper.rs`](crates/asr/src/whisper.rs) — look for `transcribe_cli` and the scratch directory cleanup.

## Models

Jot supports the standard Whisper model family. Pick the one that fits your hardware:

| Model | Size | Speed (modern CPU) | Accuracy |
|---|---|---|---|
| `ggml-tiny.en` | 78 MB | Fastest (~80ms) | OK for commands, rough for prose |
| `ggml-base.en` | 148 MB | Fast (~150ms) | Good balance |
| **`ggml-small.en`** (default) | 466 MB | Balanced (~300ms) | Solid for most use |
| `ggml-medium.en` | 1.5 GB | Slow on CPU (~800ms) | High accuracy, English-only |
| `ggml-large-v3-turbo-q5_0` | 574 MB | Moderate (~400ms), fast on GPU | Highest accuracy, multilingual |

Models download from [HuggingFace](https://huggingface.co/ggerganov/whisper.cpp) on demand, SHA-256 verified. If you have an NVIDIA GPU, `large-v3-turbo` with CUDA is the sweet spot — all turbo's quality at near-realtime speed.

## Tech stack

- **Core**: Rust + [Tauri 2.0](https://tauri.app)
- **UI**: React 18 + TypeScript, Vite
- **ASR**: [whisper.cpp](https://github.com/ggerganov/whisper.cpp) (ggml format) via a persistent HTTP server sidecar
- **LLM polish**: [llama.cpp](https://github.com/ggerganov/llama.cpp) via a persistent HTTP server sidecar (bundled polish model: Qwen2.5-1.5B)
- **Audio**: CPAL / WASAPI
- **Fonts**: Fraunces (italic serif), Inter, JetBrains Mono

Workspace layout:

```
Promptloom/                       ← will be renamed to Jot/
├── apps/desktop/                 Tauri + React app shell
│   ├── src/                      React UI
│   └── src-tauri/                Rust backend + Tauri commands
├── crates/
│   ├── audio/                    WASAPI capture
│   ├── asr/                      whisper.cpp integration
│   ├── commands/                 Voice commands + transforms
│   ├── core/                     Orchestrator + state machine
│   ├── llm-polish/               llama.cpp sidecar + Ollama fallthrough
│   ├── output-windows/           Clipboard + SendInput
│   ├── vocabulary/               Dictionary engine
│   └── bench/                    Latency + WER benchmark harness
├── tools/                        Prebuilt whisper-server.exe + friends
├── models/                       Model manifest (SHA-256 hashes)
└── docs/                         ADRs, privacy audit, release notes
```

## Build from source

Requires Rust 1.78+, Node.js 20+, and the [Tauri prerequisites](https://tauri.app/v2/guides/prerequisites/) for Windows (Microsoft C++ Build Tools + WebView2 runtime).

```powershell
git clone https://github.com/sadlife35/jot.git
cd jot

# Install frontend deps
cd apps/desktop
npm install

# Development mode (hot-reloads)
npm run tauri dev

# Production installer
npm run tauri build
# Output: apps/desktop/src-tauri/target/release/bundle/nsis/Jot_0.1.0_x64-setup.exe
```

You'll also need `whisper-server.exe` from the whisper.cpp project built for Windows. Place it in `tools/` or anywhere on PATH, or set `PROMPTLOOM_WHISPER_SERVER_BIN` to its full path. The repo's `tools/` folder already contains a CPU-only build; rebuild with `-DGGML_CUDA=ON` for GPU acceleration.

### Tests

```powershell
cargo test --workspace --all-targets         # 33 workspace tests
cd apps/desktop/src-tauri
cargo test                                    # 12 desktop crate tests
cargo clippy --all-targets -- -D warnings    # lint
cargo fmt --check                             # format
```

### Benchmarks

Record a handful of your own voice samples into `benches/fixtures/` (see [benches/README.md](benches/README.md) for suggested fixture list), add optional `.txt` golden transcripts, then:

```powershell
cargo run --release --bin jot-bench -- `
  --model $env:APPDATA\com.promptloom.desktop\models\ggml-small.en.bin `
  --mode both
```

The harness measures release-to-insertion latency, WER against your goldens, and verifies zero scratch-dir residue. Report lands in `benches/results/<timestamp>.md`.

## What Jot isn't

In the spirit of being honest:

- **Jot isn't a chatbot.** No prompts, no persona, no "how can I help you today." It transcribes what you say.
- **Jot isn't on Mac yet.** Windows 10/11 only. Mac port is on the roadmap but not a near-term priority.
- **Jot isn't better than Wispr Flow's cloud models.** They have fine-tuned proprietary models on cloud GPUs. Jot runs on your CPU. The accuracy difference is real on hard accents and technical speech. We've made that trade-off deliberately.
- **Jot isn't suitable for low-end hardware.** On a 7-year-old laptop, dictation latency may be uncomfortable. Try `ggml-tiny.en` first if your machine struggles.
- **The installer isn't signed yet.** SmartScreen will warn. We're working on getting a code-signing certificate.

## Roadmap

Honest current state:

- [x] Windows 10/11 dictation
- [x] Dictionary, Snippets, Transforms
- [x] Context-aware mode (code/terminal/prose)
- [x] Per-app style profiles
- [x] Meeting transcription (Notetaker)
- [x] Fast Mode
- [x] Bundled local LLM polish
- [x] SHA-verified model downloads
- [x] Benchmark harness with WER + residue testing
- [x] Privacy CI test
- [ ] **Code-signing certificate** (highest priority)
- [ ] **System audio loopback for Notetaker** (capture speakers, not just mic)
- [ ] **GPU acceleration enabled by default** (rebuild whisper-server with CUDA)
- [ ] **Launch at Windows login** toggle
- [ ] **Faster-whisper sidecar** (optional performance pack)
- [ ] **macOS support**
- [ ] **Linux support**
- [ ] **Multilingual UI**
- [ ] **In-app model picker for faster-whisper models**

## Contributing

Contributions welcome. Before submitting a PR:

1. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the DCO sign-off and commit conventions
2. Make sure `cargo test --workspace --all-targets`, `cargo clippy -- -D warnings`, and `cargo fmt --check` all pass
3. If you're adding a feature, consider whether it fits Jot's local-first philosophy — anything that phones home, requires an account, or adds cloud dependencies will be declined

Bug reports, UX feedback, and documentation PRs are the easiest wins. See [issues](https://github.com/sadlife35/jot/issues) for areas we'd love help with.

## Comparing Jot

Honest comparison with the alternatives:

| | Jot | Wispr Flow | SuperWhisper | whisper-flow |
|---|---|---|---|---|
| **Local-only** | ✅ | ❌ (cloud) | ✅ | ✅ |
| **Open source** | ✅ Apache 2.0 | ❌ | ❌ | ✅ MIT |
| **Windows** | ✅ | ✅ | ❌ | ✅ |
| **macOS** | ⏳ (planned) | ✅ | ✅ | ❌ |
| **Dictionary / vocab** | ✅ | ✅ | ❌ | ❌ |
| **Meeting transcription** | ✅ (mic-only) | ✅ | ❌ | ❌ |
| **Voice transforms** | ✅ | ❌ | ❌ | ❌ |
| **Streaming partials** | ✅ | ✅ | ✅ | ❌ |
| **GPU acceleration** | ⏳ (optional rebuild) | ✅ (their cloud) | ✅ | ✅ |
| **Installer size** | ~30 MB | ~150 MB | ~40 MB | n/a (Python) |
| **Price** | Free | $15/mo | $5 lifetime | Free |

If Wispr Flow's accuracy matters more than privacy and cost, use Wispr. If you're on Mac, use SuperWhisper. If you want the absolute minimal Python script, use whisper-flow. If you want a native Windows app with features, privacy, and no subscription — Jot.

## License

[Apache 2.0](LICENSE). Use it, modify it, bundle it into commercial products (if you keep the attribution).

## Credits

Jot stands on the shoulders of:

- [whisper.cpp](https://github.com/ggerganov/whisper.cpp) — the C++ Whisper inference engine
- [llama.cpp](https://github.com/ggerganov/llama.cpp) — local LLM inference for the polish stage
- [Tauri](https://tauri.app) — the native desktop framework
- [Fraunces](https://fonts.google.com/specimen/Fraunces) — the display typeface by Undercase Type
- OpenAI — for releasing Whisper under an MIT license

Built by [@sadlife35](https://github.com/sadlife35) and [Claude](https://claude.com/claude-code).

---

<div align="center">

*Made for people who talk faster than they type.*

</div>
