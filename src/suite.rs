//! Suite loading, validation and request generation.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::model::{Camera, Golden, Projection, RenderRequest, Requests, TestCase, VERSION};
use anyhow::{Context, Result, anyhow, bail};
use globset::Glob;
use sha2::{Digest, Sha256};

pub(crate) const MAX_DIMENSION: u32 = 16_384;
pub(crate) const MAX_PIXELS: u64 = 64_000_000;

#[derive(Clone, Debug)]
pub struct Suite {
    pub(crate) root: PathBuf,
    pub(crate) cases: Vec<TestCase>,
}

impl Suite {
    /// Open a suite directory, loading and validating every `t/*.toml` case.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let root = root
            .canonicalize()
            .with_context(|| format!("cannot open suite root {}", root.display()))?;
        if !root.is_dir() {
            bail!("suite root is not a directory: {}", root.display());
        }

        let mut files = Vec::new();
        let definitions = root.join("t");
        if definitions.is_dir() {
            for entry in fs::read_dir(&definitions)
                .with_context(|| format!("cannot read {}", definitions.display()))?
            {
                let path = entry
                    .with_context(|| format!("cannot read entry in {}", definitions.display()))?
                    .path();
                if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                    files.push(path);
                }
            }
        }
        files.sort();

        let mut cases = Vec::new();
        let mut ids = HashSet::new();
        for path in files {
            check_contained(&root, &path, "case definition")?;
            let text = fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let case: TestCase = toml::from_str(&text)
                .with_context(|| format!("cannot parse {}", path.display()))?;
            validate_case(&case).with_context(|| format!("invalid case in {}", path.display()))?;

            if !ids.insert(case.id.to_ascii_lowercase()) {
                bail!("duplicate case id: {}", case.id);
            }

            check_contained(&root, &case.fixture, "fixture")?;
            for path in &case.attachments {
                check_attachment(&root, path)?;
            }
            for view in &case.views {
                if let Some(golden) = &view.golden {
                    check_contained(&root, &golden.image, "golden image")?;
                }
            }

            if let Some(pin) = case.source.as_ref().and_then(|source| source.get("sha256")) {
                let pin = pin
                    .as_str()
                    .ok_or_else(|| anyhow!("case {} source.sha256 is not a string", case.id))?;
                let actual = sha256(&root.join(&case.fixture))?;
                if !actual.eq_ignore_ascii_case(pin.trim()) {
                    bail!(
                        "case {} fixture sha256 mismatch: expected {}, got {}",
                        case.id,
                        pin,
                        actual
                    );
                }
            }

            cases.push(case);
        }
        cases.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self { root, cases })
    }

    pub fn cases(&self) -> &[TestCase] {
        &self.cases
    }

    /// Select cases whose id, name or any tag matches the glob pattern.
    pub fn filter(self, pattern: &str) -> Result<Self> {
        let matcher = Glob::new(pattern)
            .with_context(|| format!("invalid filter pattern: {pattern}"))?
            .compile_matcher();
        let cases = self
            .cases
            .into_iter()
            .filter(|case| {
                matcher.is_match(&case.id)
                    || matcher.is_match(&case.name)
                    || case.tags.iter().any(|tag| matcher.is_match(tag))
            })
            .collect();
        Ok(Self {
            root: self.root,
            cases,
        })
    }
}

/// Structural validation only; no filesystem access.
pub(crate) fn validate_case(case: &TestCase) -> Result<()> {
    validate_name(&case.id, "case id")?;
    if case.name.trim().is_empty() {
        bail!("case name must not be blank");
    }
    let mut view_names = HashSet::new();
    for view in &case.views {
        validate_name(&view.name, "view name")?;
        if !view_names.insert(view.name.to_ascii_lowercase()) {
            bail!("case {} has colliding view names: {}", case.id, view.name);
        }
        if let Some(camera) = &view.camera {
            validate_camera(camera)?;
        }
        if let Some(golden) = &view.golden {
            validate_golden_meta(golden)?;
        }
    }

    validate_relative(&case.fixture, "fixtures", "fixture")?;
    for path in &case.attachments {
        let prefix = if path.starts_with("generators") {
            "generators"
        } else {
            "attachments"
        };
        validate_relative(path, prefix, "attachment")?;
    }
    if case.expect.intent.trim().is_empty()
        || case.expect.scene.trim().is_empty()
        || case
            .expect
            .expected
            .iter()
            .all(|value| value.trim().is_empty())
    {
        bail!(
            "case {} must define intent, scene and a nonblank expected criterion",
            case.id
        );
    }

    if let Some(viewport) = &case.render.viewport {
        if viewport.width == 0
            || viewport.height == 0
            || viewport.width > MAX_DIMENSION
            || viewport.height > MAX_DIMENSION
        {
            bail!(
                "case {} viewport dimensions must be 1..={}: {}x{}",
                case.id,
                MAX_DIMENSION,
                viewport.width,
                viewport.height
            );
        }
        let pixels = u64::from(viewport.width) * u64::from(viewport.height);
        if pixels > MAX_PIXELS {
            bail!(
                "case {} viewport exceeds 64 megapixels: {}x{}",
                case.id,
                viewport.width,
                viewport.height
            );
        }
    }
    Ok(())
}

/// Build one deterministic request per view; a case without views uses `default`.
pub(crate) fn build_requests(cases: &[TestCase]) -> Result<Requests> {
    if cases.is_empty() {
        bail!("no test cases");
    }
    let mut case_ids = HashSet::new();
    let mut request_ids = HashSet::new();
    let mut requests = Vec::new();
    for case in cases {
        validate_case(case)?;
        if !case_ids.insert(case.id.to_ascii_lowercase()) {
            bail!("duplicate case id: {}", case.id);
        }
        if case.views.is_empty() {
            push_request(case, "default", None, &mut request_ids, &mut requests)?;
        } else {
            for view in &case.views {
                push_request(
                    case,
                    &view.name,
                    view.camera.as_ref(),
                    &mut request_ids,
                    &mut requests,
                )?;
            }
        }
    }
    Ok(Requests {
        version: VERSION,
        requests,
    })
}

fn push_request(
    case: &TestCase,
    name: &str,
    camera: Option<&Camera>,
    request_ids: &mut HashSet<String>,
    requests: &mut Vec<RenderRequest>,
) -> Result<()> {
    let id = format!("{}.{}", case.id, name);
    if !request_ids.insert(id.to_ascii_lowercase()) {
        bail!("duplicate request id: {id}");
    }

    let mut requires = case.requires.clone();
    let mut add = |requirement: &str| {
        if !requires.iter().any(|existing| existing == requirement) {
            requires.push(requirement.to_owned());
        }
    };
    if case.render.viewport.is_some() {
        add("viewport");
    }
    if case.render.background.is_some() {
        add("background");
    }
    for key in case.render.settings.keys() {
        add(key);
    }
    if let Some(camera) = camera {
        match &camera.projection {
            Projection::Perspective => add("perspective"),
            Projection::Orthographic => add("orthographic"),
        }
    }

    let output = PathBuf::from(format!("images/{id}.png"));
    requests.push(RenderRequest {
        id,
        fixture: case.fixture.clone(),
        output,
        requires,
        render: case.render.clone(),
        camera: camera.cloned(),
    });
    Ok(())
}

pub(crate) fn sha256(path: &Path) -> Result<String> {
    let mut file =
        fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = file
            .read(&mut chunk)
            .with_context(|| format!("cannot hash {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    let digest = hasher.finalize();
    let mut encoded = String::with_capacity(64);
    for byte in digest.iter() {
        write!(&mut encoded, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(encoded)
}

pub(crate) fn check_attachment(root: &Path, relative: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for part in relative.components() {
        path.push(part);
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("cannot inspect attachment {}", path.display()))?;
        if meta.is_symlink() {
            bail!("symlink in attachment path: {}", path.display());
        }
    }
    if !path.is_file() {
        bail!("attachment is not a regular file: {}", path.display());
    }
    Ok(())
}

fn check_contained(root: &Path, relative: &Path, what: &str) -> Result<()> {
    let path = root.join(relative);
    let canonical = path
        .canonicalize()
        .with_context(|| format!("cannot open {} {}", what, path.display()))?;
    if !canonical.starts_with(root) {
        bail!("{} escapes suite root: {}", what, path.display());
    }
    if !canonical.is_file() {
        bail!("{} is not a regular file: {}", what, path.display());
    }
    Ok(())
}

fn validate_name(value: &str, what: &str) -> Result<()> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        bail!("{what} must match [a-zA-Z0-9_-]+: {value}");
    }
    Ok(())
}

fn validate_relative(path: &Path, prefix: &str, what: &str) -> Result<()> {
    let text = path
        .to_str()
        .ok_or_else(|| anyhow!("{what} path is not valid UTF-8"))?;
    if text.is_empty() || path.is_absolute() || text.contains('\\') {
        bail!("{what} path must be a portable relative path: {text}");
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            bail!("{what} path is not portable and normal: {text}");
        }
    }
    let parts: Vec<&str> = text.split('/').collect();
    if parts.len() < 2
        || parts[0] != prefix
        || parts
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        bail!("{what} path must be a normal relative path under {prefix}/: {text}");
    }
    Ok(())
}

fn validate_golden_meta(golden: &Golden) -> Result<()> {
    validate_relative(&golden.image, "goldens", "golden image")?;
    if !golden
        .image
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        bail!("golden image must have a .png extension");
    }
    if golden.minecraft_version.trim().is_empty() {
        bail!("golden minecraft_version must not be blank");
    }
    if golden.description.trim().is_empty() {
        bail!("golden description must not be blank");
    }
    Ok(())
}

fn validate_camera(camera: &Camera) -> Result<()> {
    for vector in [&camera.eye, &camera.target, &camera.up] {
        if !vector.iter().all(|value| value.is_finite()) {
            bail!("camera coordinates must be finite");
        }
    }

    let direction = [
        camera.target[0] - camera.eye[0],
        camera.target[1] - camera.eye[1],
        camera.target[2] - camera.eye[2],
    ];
    if direction == [0.0; 3] {
        bail!("camera eye and target must differ");
    }
    if camera.up == [0.0; 3] {
        bail!("camera up vector must not be zero");
    }
    let cross = [
        direction[1] * camera.up[2] - direction[2] * camera.up[1],
        direction[2] * camera.up[0] - direction[0] * camera.up[2],
        direction[0] * camera.up[1] - direction[1] * camera.up[0],
    ];
    if cross == [0.0; 3] {
        bail!("camera up vector must not be parallel to the view direction");
    }

    match &camera.projection {
        Projection::Perspective => {
            match camera.vertical_fov {
                Some(fov) if fov.is_finite() && fov > 0.0 && fov < 180.0 => {}
                Some(_) => bail!("perspective vertical_fov must be finite and in (0, 180)"),
                None => bail!("perspective camera requires vertical_fov"),
            }
            if camera.height.is_some() {
                bail!("perspective camera must not set orthographic height");
            }
        }
        Projection::Orthographic => {
            match camera.height {
                Some(height) if height.is_finite() && height > 0.0 => {}
                Some(_) => bail!("orthographic height must be finite and positive"),
                None => bail!("orthographic camera requires height"),
            }
            if camera.vertical_fov.is_some() {
                bail!("orthographic camera must not set perspective vertical_fov");
            }
        }
    }
    Ok(())
}
