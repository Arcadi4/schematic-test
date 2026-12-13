//! Command-line front end for file-based schematic rendering tests.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use schematic_test::{Run, Status, Suite};

mod review;

/// Prepare file-based rendering runs and collect their results.
///
/// A suite has `t/*.toml` cases, `fixtures/` schematics and optional
/// `goldens/` Minecraft PNGs. Workflow:
///
///   1. prepare SUITE --output RUN [--filter GLOB]
///      Writes plan.json, requests.json and copies fixtures/goldens into RUN.
///   2. A file consumer reads RUN/requests.json, writes RUN/images/<id>.png
///      and RUN/results.json, then exits. No renderer is built in.
///   3. collect RUN
///      Writes manifest.json and review.json; exits 1 for error/timeout/crash.
///   4. review RUN
///      Lists visual verdicts. Use --id and --status to record one.
///
/// Files
/// -----
///   t/*.toml        Required: id, name, fixture, [expect]. Optional: attachments, tags,
///                   requires, [render], [[views]], [source]; source.sha256
///                   pins the fixture. Unknown fields are rejected; keys inside
///                   [render.settings] and [source] are freeform.
///   [render.settings] keys are case-defined capabilities folded into
///   `requires`; a consumer that does not recognize a key should report
///   status "unsupported". Example: `view_from = "south"` on a camera-less
///   view means upright face-on from +Z toward -Z, with the consumer
///   auto-fitting using its own projection and dimensions unless constrained.
///   Any file consumer may implement these conventions.
///   requests.json   {"version":1,"requests":[{"id":"case.view","fixture":"...",
///                   "output":"images/case.view.png","requires":[...],
///                   "render":{...},"camera":{...}}]}
///                   One request per view; no expectations or goldens.
///   results.json    {"version":1,"renderer":null,"results":[{"id":"case.view",
///                   "status":"success","image":"images/case.view.png",
///                   "message":null,"duration_ms":12,"diagnostics":null}]}
///                   status: success|error|timeout|crash|unsupported;
///                   unsupported is reported but does not fail the run.
///   manifest.json   {"version":1,"renderer":null,"cases":[...],"results":[...]}
///   review.json     {"version":1,"reviews":[{"id":"case.view","status":"pending"}]}
///                   Successful images only; humans/agents edit status
///                   (pending/pass/fail/inconclusive) and notes.
///
/// Coordinates
/// -----------
///   +x east, +y up, +z south; camera eye/target/up are [x,y,z] block centres,
///   vertical_fov is degrees (perspective), height is blocks (orthographic).
///   Viewports are width x height pixels, 1..=16384, <=64 megapixels.
///   IDs/view names: ASCII [a-zA-Z0-9_-], case-insensitively unique; no views
///   means one `default` view.
///
/// Example case (t/t0001-unicode.toml)
/// ------------------------------------
///   id = "t0001-unicode"
///   name = "Unicode glyph fidelity"
///   fixture = "fixtures/unicode.litematic"
///   tags = ["unicode", "text"]
///
///   [render]
///   background = "#101012"
///   [render.viewport]
///   width = 640
///   height = 360
///   [render.settings]
///   ao = true
///   view_from = "south"
///
///   [expect]
///   intent = "Render the Unicode glyphs faithfully, left to right, top to bottom"
///   scene = "A wall of text with mixed Unicode glyphs"
///   expected = ["alpha", "β", "漢字", "emoji"]
///   failure_indicators = ["missing glyph boxes"]
///
///   [[views]]
///   name = "default"
///   [views.golden]
///   image = "goldens/t0001-unicode.png"
///   minecraft_version = "1.21.1"
///   description = "Creative view, default resource pack, noon, no mipmaps"
///
///   [[views]]
///   name = "close"
///   [views.camera]
///   projection = "perspective"
///   eye = [0.0, 2.0, 3.0]
///   target = [0.0, 1.5, 1.0]
///   up = [0.0, 1.0, 0.0]
///   vertical_fov = 60.0
#[derive(Debug, Parser)]
#[command(name = "schematic-test", version, verbatim_doc_comment)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a fresh run directory from a suite.
    ///
    /// SUITE defaults to the current directory and --output must not already
    /// exist. --filter is a glob matched against case ids, names and tags.
    Prepare {
        /// Suite root containing t/*.toml (default: current directory)
        #[arg(value_name = "SUITE", default_value = ".")]
        suite: PathBuf,

        /// New run directory to create; must not exist
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,

        /// Glob matched against case ids, names and tags
        #[arg(long, value_name = "GLOB")]
        filter: Option<String>,
    },

    /// Validate a finished run and write manifest.json and review.json.
    ///
    /// Exits 1 for error/timeout/crash results; `unsupported` is reported
    /// separately and does not fail the run.
    Collect {
        /// Run directory produced by `prepare`
        #[arg(value_name = "DIR")]
        dir: PathBuf,
    },

    /// List visual verdicts, record one, or check that all images passed.
    Review(review::Review),
}

fn main() -> ExitCode {
    match cli() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("schematic-test: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn cli() -> Result<ExitCode> {
    let args = Cli::parse();
    match args.command {
        Command::Review(review) => review.run(),
        Command::Prepare {
            suite,
            output,
            filter,
        } => {
            let found = Suite::open(&suite)
                .with_context(|| format!("opening suite {}", suite.display()))?;
            let found = match filter {
                Some(pattern) => found
                    .filter(&pattern)
                    .with_context(|| format!("filtering cases with `{pattern}`"))?,
                None => found,
            };
            let run = found
                .prepare(&output)
                .with_context(|| format!("preparing run {}", output.display()))?;
            println!(
                "prepared {} render request(s) in {}",
                run.requests().len(),
                output.display()
            );
            println!("  plan:     {}", output.join("plan.json").display());
            println!("  requests: {}", output.join("requests.json").display());
            println!(
                "Render each request, write results.json, then run schematic-test collect {}",
                output.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Collect { dir } => {
            let run = Run::open(&dir).with_context(|| format!("opening run {}", dir.display()))?;
            let report = run
                .collect()
                .with_context(|| format!("collecting run {}", dir.display()))?;

            let mut success = 0usize;
            let mut failed = 0usize;
            let mut unsupported = 0usize;
            for result in &report.results {
                println!(
                    "  {}: {:?} {}",
                    result.id,
                    result.status,
                    result.message.as_deref().unwrap_or_default()
                );
                match result.status {
                    Status::Success => success += 1,
                    Status::Unsupported => unsupported += 1,
                    Status::Error | Status::Timeout | Status::Crash => failed += 1,
                }
            }

            println!(
                "collected {} case(s): {} success, {} failed, {} unsupported",
                report.cases.len(),
                success,
                failed,
                unsupported
            );
            println!("  manifest: {}", dir.join("manifest.json").display());
            println!(
                "  review:   {} ({success} pending)",
                dir.join("review.json").display()
            );
            if unsupported > 0 {
                println!("{unsupported} unsupported result(s) recorded; not failures");
            }
            if report.has_failures() {
                eprintln!("schematic-test: run has error, timeout or crash results");
                Ok(ExitCode::FAILURE)
            } else {
                println!("run collected successfully");
                Ok(ExitCode::SUCCESS)
            }
        }
    }
}
