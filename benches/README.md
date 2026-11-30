# Jot benchmark harness

Measures the real end-to-end latency, Word Error Rate against a human-written
reference, and the no-residue privacy claim on your actual machine. Numbers
published in the README / landing page MUST come from these runs.

## Fixtures

`fixtures/` holds short WAV files that cover the common dictation shapes.
These are **user-recorded** (not committed to the repo) because they are
your voice. Record them with any voice recorder app at any sample rate; the
loader downmixes and resamples to 16 kHz mono.

For each `<name>.wav` you can drop a sibling `<name>.txt` containing the
exact words you said, lowercased, with normal punctuation. The harness uses
it to compute Word Error Rate. Fixtures without a golden skip the WER
column — they still produce latency measurements.

Suggested fixture set:

| File              | What to say                                                      | Why                     |
|-------------------|------------------------------------------------------------------|-------------------------|
| `short.wav`       | "Hello world"                                                    | smallest realistic case |
| `prose.wav`       | "Open the terminal and run the test suite before pushing"        | normal English prose    |
| `dev_terms.wav`   | "Deploy the service to Supabase using the Postgres backend"     | developer vocabulary    |
| `code.wav`        | "Rust TypeScript and Tauri version two"                          | tech acronyms           |
| `long.wav`        | *(any 10-second paragraph)*                                     | long-form dictation     |
| `noisy.wav`       | prose with keyboard typing in the background                     | moderate noise          |
| `fillers.wav`     | "Um, I think, uh, we should ship this"                           | polish stage exercise   |
| `commands.wav`    | "Hello comma world period new paragraph goodbye"                 | dictation command parse |
| `pause.wav`       | Short sentence with a mid-sentence pause of about 1 second       | pause handling          |
| `endings.wav`     | A sentence that trails off: "Maybe we should…"                   | trailing-off end        |

Record them, drop the WAVs + matching `.txt` goldens in this folder, and run:

```powershell
cargo run --release --bin jot-bench -- `
  --model "$env:APPDATA\com.promptloom.desktop\models\ggml-small.en.bin" `
  --mode both
```

Pass `--mode fast` to skip polish (quicker suite run), or `--mode polished`
to only measure the LLM pipeline. `--mode both` runs each fixture through
both back-to-back so you get a direct comparison.

## What it measures

**Per fixture, per mode:**
- **cold inference** — first transcribe, including whisper-server spin-up
- **warm inference** — 5 back-to-back transcribes, p50 + p95
- **total latency** — whisper + post-processing stage (deterministic for fast,
  deterministic + llama for polished)
- **WER** — word-level Levenshtein distance against the golden, as a percent
  of reference word count. Case- and punctuation-insensitive per standard
  ASR evaluation. 0% = perfect, higher = worse.

**Per suite:**
- Suite p50 / p95 across all fixtures, per mode
- Mean WER across all fixtures with goldens, per mode
- **Polish cost** — direct p50 delta: how many ms the LLM stage adds vs fast
- **Residue leak count** — after every transcribe, scans the scratch dir and
  fails the suite if any `.wav`/`.pcm` lingered. Privacy claim as a test, not
  a doc promise.

Output lands in `benches/results/` as a timestamped Markdown report. Rerun it
after changes to prove you didn't regress.

## Reading the report

The headline table at the top looks like:

| Mode | p50 latency | p95 latency | Mean WER |
|---|---|---|---|
| Fast | 340 ms | 680 ms | 4.2% |
| Polished | 1210 ms | 1980 ms | 3.1% |

**Polish cost: 870 ms added vs Fast (p50)**

That tells you: on this machine, with these fixtures, polish adds ~870 ms per
dictation and recovers ~1.1% WER. Whether that's worth it is a product
decision; the harness just gives you the numbers.

**Important**: polished mode only runs if the bundled polish infrastructure
is resolvable. That means `llama-server.exe` must be discoverable by the
same lookup the app uses, AND a `.gguf` polish model must exist either
next to the whisper model under `polish/` or at the path you pass to
`--polish-model`. If anything's missing, the suite drops to fast-only and
prints a notice.

## Privacy

`--write-transcripts` is OFF by default. Reports contain latency numbers,
WER percentages, and fixture filenames — not your spoken content. Pass the
flag only for human inspection; the report will then include golden, fast,
and polished transcripts side-by-side.

## Why a binary and not `cargo bench`

`cargo bench` uses the libtest harness which doesn't play nicely with
subprocess work (whisper-cli, whisper-server, llama-server are all children).
A plain binary with `std::time::Instant` snapshots is simpler, correctly
measures the subprocess sidecars, and makes the output a Markdown file you
can paste into a GitHub release.
