//! Wire-format model for schematic-test.
//!
//! All structs are plain data: they are serialized as snake_case JSON or TOML
//! with absent `Option` fields omitted. The library owns no renderer; file
//! consumers read `requests.json`, write `results.json` and PNGs, and the
//! collector turns those into `manifest.json` and `review.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Protocol version required by every versioned JSON file (`requests.json`,
/// `plan.json`, `results.json`, `manifest.json`, `review.json`).
pub const VERSION: u32 = 1;

/// One test case, loaded from a `t/*.toml` file.
///
/// Required fields: `id`, `name`, `fixture`, `expect`. `fixture` is relative to
/// the suite root (for example `fixtures/unicode.litematic`). `tags`, `requires`,
/// `render` and `views` default to empty; `source` is free metadata and may
/// carry a `sha256` pin that is checked by the suite.
///
/// ```toml
/// id = "t0001-unicode"
/// name = "Unicode glyph fidelity"
/// fixture = "fixtures/unicode.litematic"
/// tags = ["unicode", "text"]
///
/// [render]
/// background = "#101012"
/// [render.viewport]
/// width = 640
/// height = 360
///
/// [expect]
/// intent = "Render the Unicode glyphs faithfully, left to right, top to bottom"
/// scene = "A wall of text with mixed Unicode glyphs"
/// expected = ["alpha", "β", "漢字", "emoji"]
///
/// [[views]]
/// name = "default"
/// ```
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TestCase {
    /// Stable identifier; ASCII `[a-zA-Z0-9_-]`, case-insensitively unique.
    pub id: String,
    /// Human-readable title used for filtering and reports.
    pub name: String,
    /// Suite-relative path to the schematic, under `fixtures/`.
    pub fixture: PathBuf,
    /// Reviewer-only files under `attachments/` or `generators/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<PathBuf>,
    /// Free-form labels; the CLI filter matches ids, names and tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Capabilities a renderer must advertise for this case.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Default render settings for every view of this case.
    #[serde(default)]
    pub render: RenderOptions,
    /// Named views; an empty list means one unnamed default view.
    #[serde(default)]
    pub views: Vec<View>,
    /// What a renderer is expected to show and what counts as a failure.
    pub expect: Expectation,
    /// Optional provenance metadata; `source.sha256` pins the fixture bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
}

/// Human-authored acceptance criteria for a case.
///
/// `intent`, `scene` and `expected` are required. `failure_indicators` and
/// `allowed_variation` default to empty and are carried into the plan and
/// manifest, never into render requests.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Expectation {
    /// What the image is supposed to demonstrate.
    pub intent: String,
    /// A short description of the scene shown.
    pub scene: String,
    /// Rendered facts that must be readable in the image, in order.
    pub expected: Vec<String>,
    /// Observable signs of defects that must not appear in the image.
    #[serde(default)]
    pub failure_indicators: Vec<String>,
    /// Differences a reviewer may accept as equivalent.
    #[serde(default)]
    pub allowed_variation: Vec<String>,
}

/// Renderer-agnostic settings, shared by cases and rendered into requests.
///
/// `settings` is open-ended: case authors define the capability keys a
/// renderer must honor, with free-form values. Keys are folded into
/// `RenderRequest::requires`; a consumer that does not recognize a key should
/// report `Status::Unsupported` for that request.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RenderOptions {
    /// Output size in pixels; 1..=16384 per axis and at most 64 megapixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<Viewport>,
    /// Optional background description (for example a hex colour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Case-defined capability keys with free-form values; an unknown key should
    /// be reported as `Status::Unsupported`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub settings: Map<String, Value>,
}

/// Image dimensions in pixels.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// A named camera view of a case, optionally paired with a golden capture.
///
/// A view named `default` with no camera is the conventional primary view.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct View {
    /// ASCII `[a-zA-Z0-9_-]`, unique per case; `default` when unnamed in requests.
    pub name: String,
    /// When absent, the consumer chooses its own framing and projection.
    /// Example convention: `render.settings.view_from = "south"` on a
    /// camera-less view asks for an upright, face-on image from +Z toward -Z;
    /// the consumer auto-fits using its own projection and dimensions unless
    /// the case constrains them. This is usage guidance, not enforced here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    /// Optional Minecraft-rendered reference image; never sent to renderers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub golden: Option<Golden>,
}

/// A reference image captured directly in Minecraft for comparison by a human.
///
/// Kept in the plan and manifest only; it is copied into prepared runs but is
/// never part of a render request.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Golden {
    /// Suite-relative PNG path under `goldens/`.
    pub image: PathBuf,
    /// Nonblank game version used for the capture.
    pub minecraft_version: String,
    /// Nonblank capture provenance: game view, resource pack, time of day, etc.
    pub description: String,
}

/// Camera framing in Minecraft world space.
///
/// Axes are `+x` east, `+y` up, `+z` south; `eye`, `target` and `up` use
/// integer block centres as floating-point coordinates. `vertical_fov` is in
/// degrees for a perspective camera, `height` is vertical blocks for an
/// orthographic camera.
///
/// ```toml
/// [views.camera]
/// projection = "perspective"
/// eye = [0.0, 2.0, 3.0]
/// target = [0.0, 1.5, 1.0]
/// up = [0.0, 1.0, 0.0]
/// vertical_fov = 60.0
/// ```
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub projection: Projection,
    /// Viewer position `[x, y, z]` in block centres.
    pub eye: [f64; 3],
    /// Look-at point `[x, y, z]` in block centres.
    pub target: [f64; 3],
    /// Up vector `[x, y, z]`, normally `[0.0, 1.0, 0.0]`.
    pub up: [f64; 3],
    /// Vertical field of view in degrees (perspective only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f64>,
    /// Vertical extent in blocks (orthographic only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// Camera projection kind.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    Perspective,
    Orthographic,
}

/// One self-contained instruction in `requests.json`.
///
/// IDs are `case.view`, using `default` for the unnamed view. The assigned
/// image is `images/{id}.png`. `requires` is the union of the case's explicit
/// requirements and those implied by viewport, background, projection and
/// settings keys. Expectations are deliberately absent.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RenderRequest {
    /// `case.view`, case-insensitively unique across the run.
    pub id: String,
    /// Suite-relative schematic path, copied into the run.
    pub fixture: PathBuf,
    /// Run-relative output path, normally `images/{id}.png`.
    pub output: PathBuf,
    /// Capabilities the renderer must support.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Viewport, background and open-ended settings.
    #[serde(default)]
    pub render: RenderOptions,
    /// Framing, omitted when the view has no camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
}

/// Root of `requests.json`, the renderer-facing contract.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Requests {
    /// Must equal [`VERSION`].
    pub version: u32,
    /// Deterministically ordered render requests.
    pub requests: Vec<RenderRequest>,
}

/// Root of `plan.json`, the human-facing case list including expectations and goldens.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Plan {
    /// Must equal [`VERSION`].
    pub version: u32,
    /// Cases in suite order, with expectations retained.
    pub cases: Vec<TestCase>,
}

/// One renderer outcome in `results.json` and in the collected manifest.
///
/// A `success` result carries the exact assigned image path; a non-success
/// result carries a status, message and diagnostics instead.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RenderResult {
    /// Must match a request id exactly, once.
    pub id: String,
    /// Outcome; see [`Status`].
    pub status: Status,
    /// Run-relative PNG path, only for `Success`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PathBuf>,
    /// Human-readable reason for a non-success outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Renderer-reported wall-clock duration in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// Free-form renderer diagnostics; defaults to `null`.
    #[serde(default)]
    pub diagnostics: Value,
}

impl RenderResult {
    /// Build a successful result for the assigned image path.
    pub fn success(id: impl Into<String>, image: impl Into<PathBuf>) -> Self {
        Self {
            id: id.into(),
            status: Status::Success,
            image: Some(image.into()),
            ..Self::default()
        }
    }

    /// Build a non-success result with a status and explanation.
    ///
    /// `Unsupported` is distinct from a failure: it reports a capability gap
    /// and does not make the collected run fail.
    pub fn failure(id: impl Into<String>, status: Status, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status,
            message: Some(message.into()),
            ..Self::default()
        }
    }
}

/// Renderer outcome values used in `results.json` and `manifest.json`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Image was produced and decoded successfully.
    Success,
    /// Rendering failed for a case-specific reason.
    #[default]
    Error,
    /// Rendering exceeded its time budget.
    Timeout,
    /// Renderer process died.
    Crash,
    /// Renderer lacks a required capability; not a failure.
    Unsupported,
}

/// Root of `results.json`, supplied by file consumers.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ResultSet {
    /// Must equal [`VERSION`].
    pub version: u32,
    /// Free-form renderer metadata; defaults to `null`.
    #[serde(default)]
    pub renderer: Value,
    /// Exactly one result per request id.
    pub results: Vec<RenderResult>,
}

/// Root of `manifest.json`, produced by [`crate::Run::collect`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Report {
    /// Must equal [`VERSION`].
    pub version: u32,
    /// Renderer metadata copied from `results.json`; defaults to `null`.
    #[serde(default)]
    pub renderer: Value,
    /// Cases in the order defined by the plan.
    pub cases: Vec<TestCase>,
    /// Collected results in request order, including synthesized errors.
    pub results: Vec<RenderResult>,
}
