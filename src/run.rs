//! Prepared runs: snapshot suite inputs, publish render requests, and accept
//! native submissions. Submissions use interior mutability so callers can keep
//! iterating `run.requests()` through an immutable borrow.

use crate::collect::validate_golden;
use crate::model::{
    Plan, RenderRequest, RenderResult, Requests, ResultSet, Status, TestCase, VERSION,
};
use crate::suite::{Suite, build_requests, check_attachment, sha256};
use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

/// Write a new JSON file, buffered; refuse to replace an existing one.
pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, value)
        .with_context(|| format!("serializing {}", path.display()))?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("parsing {}", path.display()))
}

/// A run-relative path with no traversal, absolute prefix or empty component.
fn rel_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        bail!("unsafe relative path: {}", relative.display());
    }
    let path = root.join(relative);
    if !path.starts_with(root) {
        bail!("path escapes root: {}", relative.display());
    }
    Ok(path)
}

/// Resolve a suite input and confirm it stays inside the canonical suite root.
fn source_file(root: &Path, relative: &Path) -> Result<PathBuf> {
    let path = rel_path(root, relative)?;
    let canonical = path
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    if !canonical.starts_with(root) {
        bail!("input escapes suite root: {}", relative.display());
    }
    if !canonical.is_file() {
        bail!("input is not a regular file: {}", relative.display());
    }
    Ok(canonical)
}

fn copy_new(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .with_context(|| format!("creating {}", dst.display()))?;
    let mut reader = BufReader::new(File::open(src)?);
    let mut writer = BufWriter::new(output);
    io::copy(&mut reader, &mut writer)?;
    writer.flush()?;
    Ok(())
}

fn source_pin(source: Option<&Value>) -> Result<Option<&str>> {
    match source {
        None => Ok(None),
        Some(Value::Object(map)) => match map.get("sha256") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.as_str())),
            Some(_) => bail!("source.sha256 must be a string"),
        },
        Some(_) => bail!("source metadata must be an object"),
    }
}

/// Record the fixture hash in a case, checking any pin from the suite the same
/// way `suite.rs` does.
fn pin_source(case: &mut TestCase, hash: &str) -> Result<()> {
    match &mut case.source {
        None => {
            let mut map = serde_json::Map::new();
            map.insert("sha256".to_owned(), Value::String(hash.to_owned()));
            case.source = Some(Value::Object(map));
        }
        Some(Value::Object(map)) => {
            if let Some(pin) = map.get("sha256").and_then(Value::as_str)
                && !hash.eq_ignore_ascii_case(pin.trim())
            {
                bail!(
                    "case {} fixture sha256 mismatch: expected {pin}, got {hash}",
                    case.id
                );
            }
            map.insert("sha256".to_owned(), Value::String(hash.to_owned()));
        }
        Some(_) => bail!("case {} source metadata must be an object", case.id),
    }
    Ok(())
}

fn verify_pin(case: &TestCase, actual: &str) -> Result<()> {
    match source_pin(case.source.as_ref())? {
        Some(pin) if actual.eq_ignore_ascii_case(pin.trim()) => Ok(()),
        Some(pin) => bail!(
            "case {} fixture sha256 mismatch: expected {pin}, got {actual}",
            case.id
        ),
        None => bail!("case {} has no pinned fixture sha256", case.id),
    }
}

impl Suite {
    /// Prepare a fresh directory with copied inputs and a request manifest.
    pub fn prepare(&self, dir: impl AsRef<Path>) -> Result<Run> {
        let root = dir.as_ref();
        match fs::symlink_metadata(root) {
            Ok(_) => bail!("output directory already exists: {}", root.display()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("cannot inspect output directory"),
        }

        let suite_root = fs::canonicalize(&self.root).context("cannot resolve suite root")?;
        let mut plan = Plan {
            version: VERSION,
            cases: self.cases.clone(),
        };
        let mut hashes: HashMap<PathBuf, String> = HashMap::new();
        for case in &mut plan.cases {
            let hash = match hashes.get(case.fixture.as_path()) {
                Some(hash) => hash.clone(),
                None => {
                    let hash = sha256(&source_file(&suite_root, &case.fixture)?)?;
                    hashes.insert(case.fixture.clone(), hash.clone());
                    hash
                }
            };
            pin_source(case, &hash)?;
        }
        let requests = build_requests(&plan.cases)?;

        fs::create_dir_all(root)?;
        fs::create_dir_all(rel_path(root, Path::new("images"))?)?;
        let mut copied: HashSet<PathBuf> = HashSet::new();
        for case in &plan.cases {
            if copied.insert(case.fixture.clone()) {
                let src = source_file(&suite_root, &case.fixture)?;
                copy_new(&src, &rel_path(root, &case.fixture)?)?;
            }
            for path in &case.attachments {
                if copied.insert(path.clone()) {
                    check_attachment(&suite_root, path)?;
                    copy_new(&suite_root.join(path), &root.join(path))?;
                }
            }
            for view in &case.views {
                let Some(golden) = view.golden.as_ref() else {
                    continue;
                };
                let relative = golden.image.as_path();
                if copied.insert(relative.to_path_buf()) {
                    let src = source_file(&suite_root, relative)?;
                    validate_golden(&src)?;
                    copy_new(&src, &rel_path(root, relative)?)?;
                }
            }
        }

        write_json(&root.join("plan.json"), &plan)?;
        write_json(&root.join("requests.json"), &requests)?;
        let by_id = request_index(&requests);
        let run_root = fs::canonicalize(root)?;
        Ok(Run {
            root: run_root,
            plan,
            requests,
            by_id,
            state: RefCell::new(RunState {
                native: None,
                external_results: false,
            }),
        })
    }
}

#[derive(Debug)]
struct NativeState {
    results: ResultSet,
    ids: HashSet<String>,
}

#[derive(Debug)]
struct RunState {
    native: Option<NativeState>,
    external_results: bool,
}

/// A prepared run. `submit` and `submit_png` take `&self`; native results are
/// held in memory and written once by `finish_submissions` during collection.
#[derive(Debug)]
pub struct Run {
    pub(crate) root: PathBuf,
    pub(crate) plan: Plan,
    pub(crate) requests: Requests,
    by_id: HashMap<String, usize>,
    state: RefCell<RunState>,
}

fn request_index(requests: &Requests) -> HashMap<String, usize> {
    requests
        .requests
        .iter()
        .enumerate()
        .map(|(index, request)| (request.id.clone(), index))
        .collect()
}

fn empty_native_state() -> NativeState {
    NativeState {
        results: ResultSet {
            version: VERSION,
            ..ResultSet::default()
        },
        ids: HashSet::new(),
    }
}

impl Run {
    /// Reopen a prepared run, checking manifests, snapshots and goldens.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let path = dir.as_ref();
        for name in ["plan.json", "requests.json"] {
            let manifest = path.join(name);
            let meta =
                fs::symlink_metadata(&manifest).with_context(|| format!("missing {name}"))?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                bail!("{name} must be a regular file");
            }
        }
        let root = fs::canonicalize(path).context("cannot resolve run directory")?;
        let plan: Plan = read_json(&root.join("plan.json"))?;
        let requests: Requests = read_json(&root.join("requests.json"))?;
        if plan.version != VERSION {
            bail!("unsupported plan version {}", plan.version);
        }
        if requests.version != VERSION {
            bail!("unsupported requests version {}", requests.version);
        }
        if build_requests(&plan.cases)? != requests {
            bail!("plan.json and requests.json are inconsistent");
        }

        for case in &plan.cases {
            let fixture = rel_path(&root, &case.fixture)?;
            let real = fixture
                .canonicalize()
                .with_context(|| format!("missing fixture {}", fixture.display()))?;
            if !real.starts_with(&root) {
                bail!("fixture escapes run root: {}", case.fixture.display());
            }
            verify_pin(case, &sha256(&real)?)?;
            for path in &case.attachments {
                check_attachment(&root, path)?;
            }
            for view in &case.views {
                let Some(golden) = view.golden.as_ref() else {
                    continue;
                };
                let image = rel_path(&root, &golden.image)?;
                let real = image
                    .canonicalize()
                    .with_context(|| format!("missing golden {}", image.display()))?;
                if !real.starts_with(&root) {
                    bail!("golden escapes run root: {}", golden.image.display());
                }
                validate_golden(&real)?;
            }
        }

        let by_id = request_index(&requests);
        let external_results = fs::symlink_metadata(root.join("results.json")).is_ok();
        Ok(Self {
            root,
            plan,
            requests,
            by_id,
            state: RefCell::new(RunState {
                native: None,
                external_results,
            }),
        })
    }

    /// Run directory containing the snapshots and artifacts.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Requests in deterministic order, safe to iterate while submitting.
    pub fn requests(&self) -> &[RenderRequest] {
        &self.requests.requests
    }

    /// Attach renderer metadata; creates native state even without results.
    pub fn set_renderer(&mut self, metadata: Value) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if state.external_results {
            bail!("external results.json present; native submissions disabled");
        }
        state
            .native
            .get_or_insert_with(empty_native_state)
            .results
            .renderer = metadata;
        Ok(())
    }

    /// Submit one outcome. The image, when present, must be the assigned path.
    pub fn submit(&self, result: RenderResult) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if state.external_results {
            bail!("external results.json present; native submissions disabled");
        }
        let index = *self
            .by_id
            .get(&result.id)
            .ok_or_else(|| anyhow!("unknown result id: {}", result.id))?;
        let assigned = &self.requests.requests[index].output;
        if result.status != Status::Success && result.image.is_some() {
            bail!("non-success result {} must not carry an image", result.id);
        }
        if result
            .image
            .as_deref()
            .is_some_and(|image| image != assigned.as_path())
        {
            bail!(
                "result {} image must be exactly {}",
                result.id,
                assigned.display()
            );
        }
        if state
            .native
            .as_ref()
            .is_some_and(|native| native.ids.contains(&result.id))
        {
            bail!("duplicate result id: {}", result.id);
        }
        let native = state.native.get_or_insert_with(empty_native_state);
        native.ids.insert(result.id.clone());
        native.results.results.push(result);
        Ok(())
    }

    /// Write an encoded PNG to the assigned output and submit success.
    pub fn submit_png(&self, id: &str, png: &[u8]) -> Result<()> {
        let index = *self
            .by_id
            .get(id)
            .ok_or_else(|| anyhow!("unknown request id: {id}"))?;
        {
            let state = self.state.borrow();
            if state.external_results {
                bail!("external results.json present; native submissions disabled");
            }
            if state
                .native
                .as_ref()
                .is_some_and(|native| native.ids.contains(id))
            {
                bail!("duplicate result id: {id}");
            }
        }
        let output = rel_path(&self.root, &self.requests.requests[index].output)?;
        let parent = output
            .parent()
            .ok_or_else(|| anyhow!("invalid output path"))?;
        let meta = fs::symlink_metadata(parent)
            .with_context(|| format!("inspecting {}", parent.display()))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            bail!(
                "output directory is not a regular directory: {}",
                parent.display()
            );
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .with_context(|| format!("creating {}", output.display()))?;
        if let Err(err) = file.write_all(png) {
            drop(file);
            let _ = fs::remove_file(&output);
            return Err(err).with_context(|| format!("writing {}", output.display()));
        }
        drop(file);
        let result = RenderResult::success(id, self.requests.requests[index].output.clone());
        if let Err(err) = self.submit(result) {
            let _ = fs::remove_file(&output);
            return Err(err);
        }
        Ok(())
    }

    /// Persist native submissions once. Called at the start of collection;
    /// with no native state, externally supplied results are left untouched.
    pub(crate) fn finish_submissions(&self) -> Result<()> {
        let state = self.state.borrow();
        if let Some(native) = state.native.as_ref() {
            write_json(&self.root.join("results.json"), &native.results)?;
        }
        Ok(())
    }
}
