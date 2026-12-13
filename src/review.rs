use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use schematic_test::{Report, Status, VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tempfile::NamedTempFile;

#[derive(Debug, Args)]
pub struct Review {
    /// Collected run directory
    dir: PathBuf,
    /// Exact case.view identifier
    #[arg(long, requires = "status")]
    id: Option<String>,
    /// Record a visual decision for this image
    #[arg(long, requires = "id", value_enum)]
    status: Option<Verdict>,
    /// Replace the note (omit to keep it)
    #[arg(long, requires = "id")]
    note: Option<String>,
    /// Exit 1 unless at least one image was reviewed and all verdicts are pass
    #[arg(long, conflicts_with = "id")]
    check: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Pending,
    Pass,
    Fail,
    Inconclusive,
}

#[derive(Serialize, Deserialize)]
struct Queue {
    version: u32,
    reviews: Vec<Entry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    status: Verdict,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn regular_file(path: &Path) -> Result<File> {
    ensure!(fs::symlink_metadata(path)?.is_file(), "not a regular file");
    Ok(File::open(path)?)
}

impl Review {
    pub fn run(self) -> Result<ExitCode> {
        let manifest =
            regular_file(&self.dir.join("manifest.json")).context("opening manifest.json")?;
        // Lock a stable inode: writers replace review.json by rename.
        if self.id.is_some() {
            manifest.try_lock().context("locking manifest for review")?;
        }
        let report: Report =
            serde_json::from_reader(BufReader::new(&manifest)).context("invalid manifest.json")?;
        let path = self.dir.join("review.json");
        let file = regular_file(&path).context("opening review.json")?;
        let mut queue: Queue =
            serde_json::from_reader(BufReader::new(file)).context("invalid review.json")?;
        ensure!(
            report.version == VERSION && queue.version == VERSION,
            "unsupported manifest or review version"
        );
        let mut expected = HashSet::new();
        for result in &report.results {
            if result.status == Status::Success {
                ensure!(
                    expected.insert(&result.id),
                    "duplicate success: {}",
                    result.id
                );
            }
        }
        for entry in &queue.reviews {
            ensure!(
                expected.remove(&entry.id),
                "unknown or duplicate review: {}",
                entry.id
            );
        }
        ensure!(expected.is_empty(), "missing reviews for successful images");

        if let (Some(id), Some(status)) = (self.id, self.status) {
            let entry = queue
                .reviews
                .iter_mut()
                .find(|entry| entry.id == id)
                .with_context(|| format!("no successful image for {id}"))?;
            entry.status = status;
            if let Some(note) = self.note {
                entry.extra.insert("notes".into(), Value::String(note));
            }
            let mut temp = NamedTempFile::new_in(&self.dir)?;
            let mut bytes = serde_json::to_vec_pretty(&queue)?;
            bytes.push(b'\n');
            temp.write_all(&bytes)?;
            temp.persist(path)?;
        }
        for entry in &queue.reviews {
            let notes = entry
                .extra
                .get("notes")
                .and_then(Value::as_str)
                .unwrap_or_default();
            println!("{}: {:?} {notes}", entry.id, entry.status);
        }
        if self.check {
            ensure!(!queue.reviews.is_empty(), "no successful images to review");
            ensure!(
                queue.reviews.iter().all(|e| e.status == Verdict::Pass),
                "not all images passed review"
            );
        }
        Ok(ExitCode::SUCCESS)
    }
}
