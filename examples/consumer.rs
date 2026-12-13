//! Run a single-image renderer once per request. The renderer gets the request
//! as one JSON argument, runs in the run directory and writes PNG bytes to stdout.
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use anyhow::{Context, Result};
use clap::Parser;
use schematic_test::{RenderResult, Run, Status};

#[derive(Parser)]
struct Args {
    run: PathBuf,
    renderer: PathBuf,
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let mut run = Run::open(args.run)?;
    let renderer = args.renderer.canonicalize().context("resolving renderer")?;
    let name = renderer
        .file_name()
        .context("expected a renderer executable")?;
    run.set_renderer(serde_json::json!({"name": name.to_string_lossy()}))?;
    for request in run.requests() {
        let output = Command::new(&renderer)
            .current_dir(run.root())
            .arg(serde_json::to_string(request)?)
            .stderr(Stdio::inherit())
            .output()
            .with_context(|| format!("starting renderer for {}", request.id))?;
        if output.status.success() {
            run.submit_png(&request.id, &output.stdout)?;
        } else {
            let status = match output.status.code() {
                Some(3) => Status::Unsupported,
                Some(_) => Status::Error,
                None => Status::Crash,
            };
            run.submit(RenderResult::failure(
                &request.id,
                status,
                output.status.to_string(),
            ))?;
        }
    }
    let report = run.collect()?;
    for result in &report.results {
        println!("{}: {:?}", result.id, result.status);
    }
    Ok(if report.has_failures() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
