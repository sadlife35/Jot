//! Jot end-to-end benchmark harness.
//!
//! Measures the two production pipelines on each fixture WAV:
//!
//! - **fast**: whisper → deterministic cleanup (polish, capitalize, vocab).
//!   What users get when Fast Mode is on.
//! - **polished**: whisper → deterministic cleanup → bundled llama polish.
//!   What users get when Fast Mode is off. Requires `llama-server.exe` +
//!   a polish GGUF model to be resolvable, otherwise skipped with a notice.
//!
//! Reports per-fixture latency (cold + warm p50/p95), Word Error Rate against
//! a golden transcript when one is provided, and a side-by-side summary of
//! fast vs polished so you can see the actual speed/quality tradeoff on your
//! own hardware with your own voice.
//!
//! Privacy: raw transcripts are never written to disk by default. Pass
//! `--write-transcripts` only for human review.
//!
//! Residue check: scans the whisper scratch dir after every run and fails
//! the whole suite if any `.wav`/`.pcm` leaked.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use promptloom_asr::{load_wav_fixture, WhisperTranscriber};
use promptloom_core::Transcriber;
use promptloom_llm_polish::{resolve_llama_binary, LlamaServer};
use promptloom_vocabulary::{Capitalizer, Polisher, Vocabulary};

/// Warm-run sample count for p50/p95 per fixture per mode.
const WARM_SAMPLES: usize = 5;

#[derive(Copy, Clone, Debug, ValueEnum, PartialEq, Eq)]
enum Mode {
    /// Whisper → deterministic cleanup only (Fast Mode equivalent).
    Fast,
    /// Whisper → deterministic → bundled llama polish.
    Polished,
    /// Run both back-to-back so you can compare side-by-side.
    Both,
}

#[derive(Parser)]
#[command(name = "jot-bench", about = "End-to-end latency + WER harness")]
struct Args {
    /// Path to the ggml whisper model.
    #[arg(long)]
    model: PathBuf,

    /// Which pipeline(s) to measure.
    #[arg(long, value_enum, default_value_t = Mode::Both)]
    mode: Mode,

    /// Directory of fixture .wav files.
    #[arg(long, default_value = "benches/fixtures")]
    fixtures: PathBuf,

    /// Directory of golden transcripts. For each fixture `foo.wav`, looks
    /// for `foo.txt`. Missing goldens = no WER for that fixture.
    #[arg(long, default_value = "benches/fixtures")]
    goldens: PathBuf,

    /// Polish GGUF to load for polished mode. Default: auto-discover via
    /// the same lookup the app uses.
    #[arg(long)]
    polish_model: Option<PathBuf>,

    /// Where to write the Markdown report. Default: `benches/results/<ts>.md`.
    #[arg(long)]
    out: Option<PathBuf>,

    /// Include raw transcripts in the report for human inspection. Off by
    /// default so the harness itself doesn't leak content.
    #[arg(long)]
    write_transcripts: bool,

    /// Scratch dir to scan for residue. Default: OS temp / promptloom-scratch.
    #[arg(long)]
    scratch_dir: Option<PathBuf>,
}

struct ModeResult {
    /// First-run latency including any one-off setup cost. Recorded but not
    /// surfaced in the summary — noisy, dominated by whisper-server spin-up.
    #[allow(dead_code)]
    cold: Duration,
    warm_p50: Duration,
    warm_p95: Duration,
    final_text: String,
    wer_percent: Option<f64>,
    // Isolated llama contribution (warm p50) when polished mode ran.
    llama_warm_p50_ms: Option<u64>,
}

struct FixtureResult {
    name: String,
    audio_duration: Duration,
    golden: Option<String>,
    fast: Option<ModeResult>,
    polished: Option<ModeResult>,
    residue_after: usize,
}

fn percentile(mut values: Vec<Duration>, p: f64) -> Duration {
    values.sort();
    if values.is_empty() {
        return Duration::ZERO;
    }
    let idx = ((values.len() as f64 - 1.0) * p).round() as usize;
    values[idx]
}

fn scan_scratch(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|iter| {
            iter.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "wav" | "pcm"))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

/// Tokenise for WER: lowercase, keep alphanumerics + apostrophes, split on
/// anything else. This is the standard ASR evaluation convention — compares
/// what was said, not how it was punctuated.
fn tokenise_for_wer(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

/// Word-level Levenshtein distance → WER percent against reference.
fn word_error_rate(reference: &str, hypothesis: &str) -> f64 {
    let r = tokenise_for_wer(reference);
    let h = tokenise_for_wer(hypothesis);
    if r.is_empty() {
        return if h.is_empty() { 0.0 } else { 100.0 };
    }
    let n = r.len();
    let m = h.len();
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr: Vec<usize> = vec![0; m + 1];
    for i in 1..=n {
        curr[0] = i;
        for j in 1..=m {
            let cost = if r[i - 1] == h[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1) // deletion
                .min(curr[j - 1] + 1) // insertion
                .min(prev[j - 1] + cost); // sub/match
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    (prev[m] as f64 / n as f64) * 100.0
}

fn apply_deterministic(
    polisher: &Polisher,
    capitalizer: &Capitalizer,
    vocab: &Vocabulary,
    whisper_text: &str,
) -> String {
    let polished = polisher.polish(whisper_text);
    let capitalized = capitalizer.capitalize(&polished);
    vocab.apply(&capitalized)
}

fn load_golden(dir: &Path, fixture_name: &str) -> Option<String> {
    let stem = Path::new(fixture_name).file_stem()?.to_str()?;
    let candidate = dir.join(format!("{stem}.txt"));
    std::fs::read_to_string(&candidate).ok()
}

fn run_whisper_only(
    model: &Path,
    audio: &promptloom_core::AudioBuffer,
    scratch_dir: &Path,
) -> anyhow::Result<(String, Duration, Vec<Duration>, usize)> {
    let t_cold_start = Instant::now();
    let mut transcriber = WhisperTranscriber::load(model)?;
    let cold_text = transcriber
        .transcribe(audio)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let cold = t_cold_start.elapsed();

    let mut residue = scan_scratch(scratch_dir);
    let mut warm: Vec<Duration> = Vec::with_capacity(WARM_SAMPLES);
    let mut last = cold_text.clone();
    for _ in 0..WARM_SAMPLES {
        let t = Instant::now();
        last = transcriber
            .transcribe(audio)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        warm.push(t.elapsed());
    }
    residue += scan_scratch(scratch_dir);
    Ok((last, cold, warm, residue))
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    if !args.model.exists() {
        anyhow::bail!("whisper model not found: {:?}", args.model);
    }
    if !args.fixtures.exists() {
        anyhow::bail!(
            "fixtures directory not found: {:?}\n\
             Create it and record WAVs per benches/README.md.",
            args.fixtures
        );
    }

    let scratch_dir = args
        .scratch_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("promptloom-scratch"));

    // Shared deterministic pipeline.
    let polisher = Polisher::default();
    let capitalizer = Capitalizer::default();
    let vocab = Vocabulary::empty();

    // Resolve + start llama ONCE for the whole suite (expensive). Only when
    // polished mode is requested. If anything's missing, drop to fast-only.
    let mut effective_mode = args.mode;
    let mut llama: Option<LlamaServer> = None;
    if matches!(effective_mode, Mode::Polished | Mode::Both) {
        let polish_model_path = args.polish_model.clone().or_else(|| {
            // Mirror the app's lookup: <model-dir>/polish/*.gguf, then tools/.
            auto_discover_polish_model(&args.model)
        });
        match polish_model_path {
            Some(pm) if pm.exists() => match resolve_llama_binary(&pm) {
                Some(bin) => match LlamaServer::start(&bin, &pm) {
                    Ok(srv) => {
                        println!("Polish model : {} (port {})", pm.display(), srv.port());
                        llama = Some(srv);
                    }
                    Err(e) => {
                        eprintln!("llama-server failed to start: {e}");
                        eprintln!("--> dropping polished mode; running fast only.");
                        effective_mode = Mode::Fast;
                    }
                },
                None => {
                    eprintln!("llama-server.exe not resolvable near {}", pm.display());
                    eprintln!("--> dropping polished mode; running fast only.");
                    effective_mode = Mode::Fast;
                }
            },
            _ => {
                eprintln!("No polish GGUF found. Pass --polish-model, or install one.");
                eprintln!("--> dropping polished mode; running fast only.");
                effective_mode = Mode::Fast;
            }
        }
    }

    let mut fixtures: Vec<PathBuf> = std::fs::read_dir(&args.fixtures)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("wav"))
                .unwrap_or(false)
        })
        .collect();
    fixtures.sort();

    if fixtures.is_empty() {
        anyhow::bail!(
            "no .wav fixtures found in {:?}\nSee benches/README.md.",
            args.fixtures
        );
    }

    println!("Whisper model: {}", args.model.display());
    println!(
        "Fixtures : {} files in {}",
        fixtures.len(),
        args.fixtures.display()
    );
    println!("Mode : {:?}", effective_mode);
    println!("Scratch dir : {}", scratch_dir.display());
    println!();

    let mut results: Vec<FixtureResult> = Vec::new();
    let mut total_residue_leaks: usize = 0;

    for path in &fixtures {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        println!("=> {name}");

        let audio = load_wav_fixture(path)?;
        let audio_duration = audio.duration();
        let golden = load_golden(&args.goldens, &name);

        // Single whisper pass + warm-ups. Both modes share the whisper text;
        // they differ only in the post-processing stage. This matches the
        // real app — one whisper call per dictation.
        let (whisper_text, whisper_cold, whisper_warm, residue) =
            run_whisper_only(&args.model, &audio, &scratch_dir)?;
        total_residue_leaks += residue;
        let whisper_warm_p50 = percentile(whisper_warm.clone(), 0.50);
        let whisper_warm_p95 = percentile(whisper_warm.clone(), 0.95);

        // Fast = whisper + deterministic.
        let fast_result = if matches!(effective_mode, Mode::Fast | Mode::Both) {
            let t_det = Instant::now();
            let final_text = apply_deterministic(&polisher, &capitalizer, &vocab, &whisper_text);
            let det_ms = t_det.elapsed().as_millis() as u64;
            let wer = golden.as_deref().map(|g| word_error_rate(g, &final_text));
            Some(ModeResult {
                cold: whisper_cold + Duration::from_millis(det_ms),
                warm_p50: whisper_warm_p50 + Duration::from_millis(det_ms),
                warm_p95: whisper_warm_p95 + Duration::from_millis(det_ms),
                final_text,
                wer_percent: wer,
                llama_warm_p50_ms: None,
            })
        } else {
            None
        };

        // Polished = whisper + deterministic + llama polish.
        let polished_result = if matches!(effective_mode, Mode::Polished | Mode::Both) {
            if let Some(ref mut srv) = llama {
                let det_text = apply_deterministic(&polisher, &capitalizer, &vocab, &whisper_text);

                // Llama cold (first call; drops to warm cost after)
                let t_llama_cold = Instant::now();
                let polished_cold = srv.polish(&det_text).unwrap_or_else(|_| det_text.clone());
                let llama_cold_ms = t_llama_cold.elapsed().as_millis() as u64;

                // Llama warm
                let mut llama_warm: Vec<Duration> = Vec::with_capacity(WARM_SAMPLES);
                let mut polished_last = polished_cold.clone();
                for _ in 0..WARM_SAMPLES {
                    let t = Instant::now();
                    polished_last = srv.polish(&det_text).unwrap_or_else(|_| det_text.clone());
                    llama_warm.push(t.elapsed());
                }
                let llama_warm_p50 = percentile(llama_warm.clone(), 0.50);
                let llama_warm_p95 = percentile(llama_warm.clone(), 0.95);

                let wer = golden
                    .as_deref()
                    .map(|g| word_error_rate(g, &polished_last));

                Some(ModeResult {
                    cold: whisper_cold + Duration::from_millis(llama_cold_ms),
                    warm_p50: whisper_warm_p50 + llama_warm_p50,
                    warm_p95: whisper_warm_p95 + llama_warm_p95,
                    final_text: polished_last,
                    wer_percent: wer,
                    llama_warm_p50_ms: Some(llama_warm_p50.as_millis() as u64),
                })
            } else {
                None
            }
        } else {
            None
        };

        println!(
            "   audio {:.2}s  whisper cold {}ms  warm_p50 {}ms  warm_p95 {}ms",
            audio_duration.as_secs_f64(),
            whisper_cold.as_millis(),
            whisper_warm_p50.as_millis(),
            whisper_warm_p95.as_millis(),
        );
        if let Some(fr) = &fast_result {
            print!("   fast    : total warm_p50 {}ms", fr.warm_p50.as_millis());
            if let Some(w) = fr.wer_percent {
                print!("  WER {:.1}%", w);
            }
            println!();
        }
        if let Some(pr) = &polished_result {
            print!(
                "   polished: total warm_p50 {}ms (+llama {}ms)",
                pr.warm_p50.as_millis(),
                pr.llama_warm_p50_ms.unwrap_or(0)
            );
            if let Some(w) = pr.wer_percent {
                print!("  WER {:.1}%", w);
            }
            println!();
        }

        results.push(FixtureResult {
            name,
            audio_duration,
            golden,
            fast: fast_result,
            polished: polished_result,
            residue_after: residue,
        });
    }

    // Suite aggregates.
    let fast_p50 = percentile(
        results
            .iter()
            .filter_map(|r| r.fast.as_ref().map(|f| f.warm_p50))
            .collect(),
        0.50,
    );
    let fast_p95 = percentile(
        results
            .iter()
            .filter_map(|r| r.fast.as_ref().map(|f| f.warm_p95))
            .collect(),
        0.95,
    );
    let polished_p50 = percentile(
        results
            .iter()
            .filter_map(|r| r.polished.as_ref().map(|p| p.warm_p50))
            .collect(),
        0.50,
    );
    let polished_p95 = percentile(
        results
            .iter()
            .filter_map(|r| r.polished.as_ref().map(|p| p.warm_p95))
            .collect(),
        0.95,
    );
    let fast_wer_mean = mean_wer(results.iter().filter_map(|r| r.fast.as_ref()));
    let polished_wer_mean = mean_wer(results.iter().filter_map(|r| r.polished.as_ref()));

    println!();
    println!(
        "Fast     : p50 {}ms  p95 {}ms  mean WER {}",
        fast_p50.as_millis(),
        fast_p95.as_millis(),
        fmt_wer(fast_wer_mean)
    );
    if llama.is_some() {
        println!(
            "Polished : p50 {}ms  p95 {}ms  mean WER {}",
            polished_p50.as_millis(),
            polished_p95.as_millis(),
            fmt_wer(polished_wer_mean)
        );
    }
    println!("Residue leaks : {total_residue_leaks} (must be 0)");

    let out = args.out.clone().unwrap_or_else(|| {
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        PathBuf::from(format!("benches/results/{ts}.md"))
    });
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let report = build_report(
        &args,
        effective_mode,
        &results,
        fast_p50,
        fast_p95,
        fast_wer_mean,
        polished_p50,
        polished_p95,
        polished_wer_mean,
        llama.is_some(),
        total_residue_leaks,
    );
    std::fs::write(&out, report)?;
    println!();
    println!("Report : {}", out.display());

    if total_residue_leaks > 0 {
        anyhow::bail!("privacy residue check failed: {total_residue_leaks} leftover files");
    }
    Ok(())
}

fn auto_discover_polish_model(whisper_model: &Path) -> Option<PathBuf> {
    // Look next to the whisper model dir / polish/*.gguf — that's where
    // the app installs it via the in-app downloader.
    let model_dir = whisper_model.parent()?;
    let polish_dir = model_dir.join("polish");
    for entry in std::fs::read_dir(&polish_dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("gguf") {
            return Some(path);
        }
    }
    None
}

fn mean_wer<'a>(it: impl Iterator<Item = &'a ModeResult>) -> Option<f64> {
    let mut sum = 0.0;
    let mut n = 0;
    for r in it {
        if let Some(w) = r.wer_percent {
            sum += w;
            n += 1;
        }
    }
    if n == 0 {
        None
    } else {
        Some(sum / n as f64)
    }
}

fn fmt_wer(w: Option<f64>) -> String {
    match w {
        Some(v) => format!("{v:.1}%"),
        None => "n/a".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_report(
    args: &Args,
    mode: Mode,
    results: &[FixtureResult],
    fast_p50: Duration,
    fast_p95: Duration,
    fast_wer_mean: Option<f64>,
    polished_p50: Duration,
    polished_p95: Duration,
    polished_wer_mean: Option<f64>,
    has_llama: bool,
    residue_leaks: usize,
) -> String {
    use std::fmt::Write;
    let mut out = String::new();

    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    writeln!(out, "# Jot benchmark").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "- Date : {ts}").unwrap();
    writeln!(out, "- Whisper model : `{}`", args.model.display()).unwrap();
    writeln!(out, "- Mode : {mode:?}").unwrap();
    writeln!(out, "- Fixtures : {}", results.len()).unwrap();
    writeln!(out, "- Residue leaks : **{residue_leaks}** (0 = pass)").unwrap();
    writeln!(out).unwrap();

    writeln!(out, "## Suite").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "| Mode | p50 latency | p95 latency | Mean WER |").unwrap();
    writeln!(out, "|---|---|---|---|").unwrap();
    writeln!(
        out,
        "| Fast | {} ms | {} ms | {} |",
        fast_p50.as_millis(),
        fast_p95.as_millis(),
        fmt_wer(fast_wer_mean)
    )
    .unwrap();
    if has_llama {
        writeln!(
            out,
            "| Polished | {} ms | {} ms | {} |",
            polished_p50.as_millis(),
            polished_p95.as_millis(),
            fmt_wer(polished_wer_mean)
        )
        .unwrap();
        let delta_p50 = polished_p50.as_millis() as i128 - fast_p50.as_millis() as i128;
        writeln!(out).unwrap();
        writeln!(out, "**Polish cost : {delta_p50} ms added vs Fast (p50)**").unwrap();
    }
    writeln!(out).unwrap();

    writeln!(out, "## Per fixture").unwrap();
    writeln!(out).unwrap();
    writeln!(
        out,
        "| Fixture | Audio | Fast p50 | Fast WER | Polished p50 | Polished WER | Residue |"
    )
    .unwrap();
    writeln!(out, "|---|---|---|---|---|---|---|").unwrap();
    for r in results {
        let fast_cell = r
            .fast
            .as_ref()
            .map(|f| format!("{} ms", f.warm_p50.as_millis()))
            .unwrap_or_else(|| "–".into());
        let fast_wer = r
            .fast
            .as_ref()
            .and_then(|f| f.wer_percent)
            .map(|w| format!("{w:.1}%"))
            .unwrap_or_else(|| "–".into());
        let pol_cell = r
            .polished
            .as_ref()
            .map(|p| format!("{} ms", p.warm_p50.as_millis()))
            .unwrap_or_else(|| "–".into());
        let pol_wer = r
            .polished
            .as_ref()
            .and_then(|p| p.wer_percent)
            .map(|w| format!("{w:.1}%"))
            .unwrap_or_else(|| "–".into());
        writeln!(
            out,
            "| `{}` | {:.2}s | {} | {} | {} | {} | {} |",
            r.name,
            r.audio_duration.as_secs_f64(),
            fast_cell,
            fast_wer,
            pol_cell,
            pol_wer,
            r.residue_after,
        )
        .unwrap();
    }

    if args.write_transcripts {
        writeln!(out).unwrap();
        writeln!(out, "## Transcripts (for review)").unwrap();
        writeln!(out).unwrap();
        for r in results {
            writeln!(out, "### `{}`", r.name).unwrap();
            if let Some(g) = &r.golden {
                writeln!(out, "**golden**: {g}").unwrap();
            }
            if let Some(f) = &r.fast {
                writeln!(out, "**fast**: {}", f.final_text).unwrap();
            }
            if let Some(p) = &r.polished {
                writeln!(out, "**polished**: {}", p.final_text).unwrap();
            }
            writeln!(out).unwrap();
        }
    } else {
        writeln!(out).unwrap();
        writeln!(
            out,
            "_Transcripts omitted (privacy). Re-run with `--write-transcripts` to include._"
        )
        .unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wer_perfect_match_is_zero() {
        assert_eq!(word_error_rate("hello world", "hello world"), 0.0);
    }

    #[test]
    fn wer_ignores_case_and_punctuation() {
        assert_eq!(word_error_rate("Hello, world!", "hello world"), 0.0);
    }

    #[test]
    fn wer_single_substitution() {
        // 1 edit / 2 reference words = 50%
        assert!((word_error_rate("hello world", "hello worlds") - 50.0).abs() < 0.01);
    }

    #[test]
    fn wer_empty_hypothesis_against_reference() {
        assert_eq!(word_error_rate("hello world", ""), 100.0);
    }

    #[test]
    fn wer_both_empty_is_zero() {
        assert_eq!(word_error_rate("", ""), 0.0);
    }
}
