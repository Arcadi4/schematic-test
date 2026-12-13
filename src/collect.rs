use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind};
use std::path::Path;

use anyhow::{Context, Result, bail};
use png::{Decoder, Limits};
use serde::Serialize;

use crate::model::{RenderRequest, RenderResult, Report, ResultSet, Status, VERSION};
use crate::run::{Run, write_json};
use crate::suite::{MAX_DIMENSION, MAX_PIXELS};

const MAX_DECODE_BYTES: usize = 512 * 1024 * 1024;
const DECODE_OVERHEAD: u64 = 16 * 1024 * 1024;

#[derive(Serialize)]
struct ReviewFile {
    version: u32,
    reviews: Vec<ReviewEntry>,
}

#[derive(Serialize)]
struct ReviewEntry {
    id: String,
    status: &'static str,
}

impl Report {
    /// Whether any result represents a true failure (unsupported is not a failure).
    pub fn has_failures(&self) -> bool {
        self.results.iter().any(|result| {
            matches!(
                result.status,
                Status::Error | Status::Crash | Status::Timeout
            )
        })
    }
}

impl Run {
    /// Consume the run and build a report from its persisted files.
    pub fn collect(self) -> Result<Report> {
        let root = fs::canonicalize(self.root.as_path()).context("cannot resolve run directory")?;
        let manifest_path = root.join("manifest.json");
        let review_path = root.join("review.json");
        for path in [&manifest_path, &review_path] {
            match fs::symlink_metadata(path) {
                Ok(_) => bail!("refusing to overwrite {}", path.display()),
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err).context("cannot check output file"),
            }
        }
        self.finish_submissions()?;
        let requests = &self.requests.requests;
        let results_path = root.join("results.json");

        let meta = match fs::symlink_metadata(&results_path) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
                bail!("results.json is not a regular file")
            }
            Ok(meta) => Some(meta),
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            Err(err) => return Err(err).context("cannot inspect results.json"),
        };

        let (renderer, mut submitted): (serde_json::Value, HashMap<String, RenderResult>) =
            match meta {
                Some(_) => {
                    let bytes = fs::read(&results_path).context("cannot read results.json")?;
                    let set: ResultSet =
                        serde_json::from_slice(&bytes).context("invalid results.json")?;
                    if set.version != VERSION {
                        bail!(
                            "unsupported results.json version {}, expected {}",
                            set.version,
                            VERSION
                        );
                    }
                    check_correspondence(requests, &set.results)?;
                    let mut by_id = HashMap::with_capacity(set.results.len());
                    for result in set.results {
                        by_id.insert(result.id.clone(), result);
                    }
                    (set.renderer, by_id)
                }
                None => (serde_json::Value::Null, HashMap::new()),
            };

        let mut results = Vec::with_capacity(requests.len());
        for request in requests {
            let result = match submitted.remove(&request.id) {
                Some(result) => check_image(&root, request, result),
                None => RenderResult::failure(request.id.as_str(), Status::Error, "missing result"),
            };
            results.push(result);
        }

        let report = Report {
            version: VERSION,
            renderer,
            cases: self.plan.cases,
            results,
        };

        let reviews: Vec<ReviewEntry> = report
            .results
            .iter()
            .filter(|result| result.status == Status::Success)
            .map(|result| ReviewEntry {
                id: result.id.clone(),
                status: "pending",
            })
            .collect();
        write_json(&manifest_path, &report).context("cannot write manifest.json")?;
        write_json(
            &review_path,
            &ReviewFile {
                version: VERSION,
                reviews,
            },
        )
        .context("cannot write review.json")?;

        Ok(report)
    }
}

/// Protocol validation: every submitted result must belong to a unique request,
/// and only successful results may carry an image.
fn check_correspondence(requests: &[RenderRequest], results: &[RenderResult]) -> Result<()> {
    let known: HashSet<&str> = requests.iter().map(|request| request.id.as_str()).collect();
    let mut seen: HashSet<&str> = HashSet::with_capacity(results.len());
    for result in results {
        if !known.contains(result.id.as_str()) {
            bail!("result for unknown request {}", result.id);
        }
        if !seen.insert(result.id.as_str()) {
            bail!("duplicate result for request {}", result.id);
        }
        if result.status != Status::Success && result.image.is_some() {
            bail!("non-success result {} must not contain an image", result.id);
        }
    }
    Ok(())
}

/// A success whose image is absent or invalid becomes an ordinary error entry.
fn check_image(root: &Path, request: &RenderRequest, mut result: RenderResult) -> RenderResult {
    if result.status != Status::Success {
        return result;
    }
    if let Err(err) = validate_success_image(root, request, result.image.as_deref()) {
        result.status = Status::Error;
        result.image = None;
        result.message = Some(format!("invalid image: {err:#}"));
    }
    result
}

fn validate_success_image(
    root: &Path,
    request: &RenderRequest,
    image: Option<&Path>,
) -> Result<()> {
    if image != Some(request.output.as_path()) {
        bail!(
            "image does not match assigned output {}",
            request.output.display()
        );
    }
    check_no_symlinks(root, &request.output)?;
    let dimensions = request
        .render
        .viewport
        .as_ref()
        .map(|viewport| (viewport.width, viewport.height));
    validate_png(&root.join(&request.output), dimensions)?;
    Ok(())
}

fn check_no_symlinks(root: &Path, relative: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        path.push(component.as_os_str());
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("cannot inspect {}", path.display()))?;
        if meta.file_type().is_symlink() {
            bail!("image path contains a symbolic link: {}", path.display());
        }
    }
    Ok(())
}

/// Decode a PNG completely with bounded allocations. Rendered and reference
/// images share the dimension limits.
pub(crate) fn validate_golden(path: &Path) -> Result<()> {
    validate_png(path, None).map(|_| ())
}

fn validate_png(path: &Path, expected_dimensions: Option<(u32, u32)>) -> Result<(u32, u32)> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("cannot inspect {}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        bail!("PNG is not a regular file: {}", path.display());
    }

    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut decoder = Decoder::new_with_limits(
        BufReader::new(file),
        Limits {
            bytes: MAX_DECODE_BYTES,
        },
    );

    let (width, height) = {
        let header = decoder.read_header_info().context("invalid PNG header")?;
        (header.width, header.height)
    };
    if width == 0 || height == 0 {
        bail!("PNG has zero dimensions");
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        bail!(
            "PNG dimensions {}x{} exceed {} per side",
            width,
            height,
            MAX_DIMENSION
        );
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        bail!("PNG {}x{} exceeds {} pixels", width, height, MAX_PIXELS);
    }
    if let Some((expected_width, expected_height)) = expected_dimensions
        && (width != expected_width || height != expected_height)
    {
        bail!(
            "PNG dimensions {}x{} differ from requested {}x{}",
            width,
            height,
            expected_width,
            expected_height
        );
    }

    decoder.set_limits(Limits {
        bytes: decode_budget(width, height),
    });
    let mut reader = decoder.read_info().context("invalid PNG metadata")?;
    if reader.info().animation_control.is_some() || reader.info().frame_control.is_some() {
        bail!("animated PNG is not allowed");
    }
    while reader
        .next_row()
        .context("PNG image data is invalid")?
        .is_some()
    {}
    reader.finish().context("PNG is incomplete")?;
    Ok((width, height))
}

fn decode_budget(width: u32, height: u32) -> usize {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    let bytes = pixels.saturating_mul(16).saturating_add(DECODE_OVERHEAD);
    usize::try_from(bytes)
        .unwrap_or(usize::MAX)
        .min(MAX_DECODE_BYTES)
}
