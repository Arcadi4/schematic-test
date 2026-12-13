//! Behavior tests for the file-based prepare/collect workflow.
//! The only schematic data used is the real supplied fixture, copied verbatim;
//! test PNGs are ordinary images, never schematic bytes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use schematic_test::{
    Camera, Golden, Projection, RenderRequest, RenderResult, Requests, ResultSet, Run, Status,
    Suite, TestCase, View, Viewport,
};

#[test]
fn review_attachments_are_local_to_the_run() {
    let mut case = small();
    let (dir, out) = suite_of(&[&case]);
    Suite::open(dir.path()).unwrap().prepare(&out).unwrap();
    let layout = "generators/unicode.txt";
    fs::remove_file(dir.path().join(layout)).unwrap();
    assert_eq!(
        fs::read(out.join(layout)).unwrap(),
        fs::read(root().join(layout)).unwrap()
    );
    Run::open(&out).unwrap();
    fs::remove_file(out.join(layout)).unwrap();
    assert!(Run::open(&out).is_err());

    case.attachments = vec!["attachments/reference.txt".into()];
    let mut other = case.clone();
    other.id = "other".into();
    let (dir, out) = suite_of(&[&case, &other]);
    fs::create_dir(dir.path().join("attachments")).unwrap();
    let reference = &case.attachments[0];
    fs::write(dir.path().join(reference), "shared reference").unwrap();
    Suite::open(dir.path()).unwrap().prepare(&out).unwrap();
    assert_eq!(
        fs::read_to_string(out.join(reference)).unwrap(),
        "shared reference"
    );

    case.attachments = vec!["generators/../fixtures/unicode.litematic".into()];
    let (dir, _) = suite_of(&[&case]);
    assert!(Suite::open(dir.path()).is_err());
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
const FIXTURE: &str = "fixtures/unicode.litematic";

fn shipped() -> TestCase {
    let suite = Suite::open(root())
        .unwrap()
        .filter("t0001-unicode")
        .unwrap();
    assert!(!suite.cases().is_empty());
    suite.cases()[0].clone()
}

fn small() -> TestCase {
    let mut case = shipped();
    case.render.viewport = Some(Viewport {
        width: 8,
        height: 8,
    });
    case
}

fn view(name: &str) -> View {
    View {
        name: name.into(),
        camera: None,
        golden: None,
    }
}

/// Build a suite from the supplied fixture copy and derived case definitions.
/// `prepare` requires a directory that does not yet exist.
fn suite_of(cases: &[&TestCase]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("t")).unwrap();
    let source = root().join(FIXTURE);
    fs::create_dir(dir.path().join("generators")).unwrap();
    let layout = "generators/unicode.txt";
    fs::copy(root().join(layout), dir.path().join(layout)).unwrap();
    for case in cases {
        let copied = dir.path().join(FIXTURE);
        fs::create_dir_all(copied.parent().unwrap()).unwrap();
        if !copied.exists() {
            fs::copy(&source, &copied).unwrap();
        }
        fs::write(
            dir.path().join("t").join(format!("{}.toml", case.id)),
            toml::to_string_pretty(case).unwrap(),
        )
        .unwrap();
    }
    let run = dir.path().join("run");
    (dir, run)
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&vec![128; (width * height) as usize])
            .unwrap();
    }
    out
}

fn dims(req: &RenderRequest) -> (u32, u32) {
    req.render
        .viewport
        .map(|v| (v.width, v.height))
        .unwrap_or((1, 1))
}

/// The intended consumer loop: borrow requests and submit through `&self`.
fn submit_all(run: &Run) {
    for request in run.requests() {
        let (width, height) = dims(request);
        run.submit_png(&request.id, &png(width, height)).unwrap();
    }
}

fn requests(dir: &Path) -> Vec<RenderRequest> {
    serde_json::from_slice::<Requests>(&fs::read(dir.join("requests.json")).unwrap())
        .unwrap()
        .requests
}

fn write_results(dir: &Path, results: Vec<RenderResult>, renderer: serde_json::Value) {
    fs::write(
        dir.join("results.json"),
        serde_json::to_vec(&ResultSet {
            version: 1,
            renderer,
            results,
        })
        .unwrap(),
    )
    .unwrap();
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_schematic-test"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn shipped_suite_renders_successfully() {
    let suite = Suite::open(root())
        .unwrap()
        .filter("t0001-unicode")
        .unwrap();
    let case = suite.cases()[0].clone();
    let temp = tempfile::tempdir().unwrap();
    let run_dir = temp.path().join("run");
    let mut run = suite.prepare(&run_dir).unwrap();
    let count = run.requests().len();
    assert!(count > 0, "the shipped case has at least one view");
    for request in run.requests() {
        assert_eq!(request.fixture, case.fixture);
        assert_eq!(
            request.output,
            PathBuf::from(format!("images/{}.png", request.id))
        );
    }
    let renderer = serde_json::json!({"name": "test-renderer"});
    run.set_renderer(renderer.clone()).unwrap();
    submit_all(&run);

    let report = run.collect().unwrap();
    assert!(!report.has_failures());
    assert_eq!(report.results.len(), count);
    assert_eq!(report.renderer, renderer);
    assert!(report.results.iter().all(|r| r.status == Status::Success));
    for file in [
        "plan.json",
        "requests.json",
        "results.json",
        "manifest.json",
        "review.json",
    ] {
        assert!(run_dir.join(file).is_file(), "{file} is written");
    }
    assert_eq!(
        fs::read(run_dir.join(&case.fixture)).unwrap(),
        fs::read(root().join(&case.fixture)).unwrap()
    );
}

#[test]
fn external_results_isolate_failures_and_unsupported() {
    let mut case = small();
    case.views = vec![view("ok"), view("bad"), view("skip")];
    let (suite_dir, run_dir) = suite_of(&[&case]);
    Suite::open(suite_dir.path())
        .unwrap()
        .prepare(&run_dir)
        .unwrap();
    let assigned = requests(&run_dir);

    let mut results = Vec::new();
    for (i, request) in assigned.iter().enumerate() {
        if i == 0 {
            let (width, height) = dims(request);
            let image = run_dir.join(&request.output);
            fs::create_dir_all(image.parent().unwrap()).unwrap();
            fs::write(&image, png(width, height)).unwrap();
            results.push(RenderResult::success(
                request.id.clone(),
                request.output.clone(),
            ));
        } else if i == 1 {
            let mut failed =
                RenderResult::failure(request.id.clone(), Status::Error, "renderer quit");
            failed.diagnostics = serde_json::json!({"code": 7});
            results.push(failed);
        } else {
            results.push(RenderResult::failure(
                request.id.clone(),
                Status::Unsupported,
                "n/a",
            ));
        }
    }
    write_results(&run_dir, results, serde_json::Value::Null);

    let report = Run::open(&run_dir).unwrap().collect().unwrap();
    assert!(report.has_failures());
    let statuses: Vec<_> = report.results.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        vec![Status::Success, Status::Error, Status::Unsupported]
    );
    assert_eq!(
        report.results[1].diagnostics,
        serde_json::json!({"code": 7})
    );
    assert!(report.results[2].image.is_none());

    // Unsupported alone is not a CLI failure.
    let (dir, run) = suite_of(&[&small()]);
    Suite::open(dir.path()).unwrap().prepare(&run).unwrap();
    let rows = requests(&run)
        .into_iter()
        .map(|r| RenderResult::failure(r.id, Status::Unsupported, "n/a"))
        .collect();
    write_results(&run, rows, serde_json::Value::Null);
    assert!(cli(&["collect", run.to_str().unwrap()]).status.success());
}

#[test]
fn invalid_images_become_error_entries() {
    let check = |setup: &dyn Fn(&Path, &PathBuf)| {
        let (dir, run_dir) = suite_of(&[&small()]);
        Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
        let assigned = requests(&run_dir);
        setup(&run_dir, &assigned[0].output);
        write_results(
            &run_dir,
            vec![RenderResult::success(
                assigned[0].id.clone(),
                assigned[0].output.clone(),
            )],
            serde_json::Value::Null,
        );
        let report = Run::open(&run_dir).unwrap().collect().unwrap();
        assert_eq!(report.results[0].status, Status::Error);
    };

    check(&|dir, output| fs::write(dir.join(output), b"not a png").unwrap());
    check(&|dir, output| {
        fs::create_dir_all(dir.join(output).parent().unwrap()).unwrap();
        fs::write(dir.join(output), png(2, 2)).unwrap(); // requested 8x8
    });
    check(&|_dir, _output| {}); // success with no image file

    // A valid PNG outside the run is never followed.
    let outside = tempfile::tempdir().unwrap();
    let external = outside.path().join("external.png");
    fs::write(&external, png(8, 8)).unwrap();
    let (dir, run_dir) = suite_of(&[&small()]);
    Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    let assigned = requests(&run_dir);
    write_results(
        &run_dir,
        vec![RenderResult::success(assigned[0].id.clone(), external)],
        serde_json::Value::Null,
    );
    assert_eq!(
        Run::open(&run_dir).unwrap().collect().unwrap().results[0].status,
        Status::Error
    );
}

#[test]
fn malformed_results_are_protocol_errors() {
    let make = |rows: Vec<RenderResult>| {
        let (dir, run_dir) = suite_of(&[&small()]);
        Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
        write_results(&run_dir, rows, serde_json::Value::Null);
        Run::open(&run_dir).and_then(Run::collect).is_err()
    };
    let (dir, run_dir) = suite_of(&[&small()]);
    Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    let id = requests(&run_dir)[0].id.clone();

    assert!(make(vec![
        RenderResult::failure(id.clone(), Status::Error, "a"),
        RenderResult::failure(id.clone(), Status::Error, "b"),
    ])); // duplicate id
    assert!(make(vec![RenderResult::failure(
        "unknown",
        Status::Error,
        "x"
    )]));
    let mut with_image = RenderResult::failure(id, Status::Error, "x");
    with_image.image = Some(PathBuf::from("images/other.png"));
    assert!(make(vec![with_image])); // non-success may not carry an image

    let (dir, run_dir) = suite_of(&[&small()]);
    Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    fs::write(
        run_dir.join("results.json"),
        serde_json::json!({"version": 99, "renderer": null, "results": []}).to_string(),
    )
    .unwrap();
    assert!(Run::open(&run_dir).and_then(Run::collect).is_err());
}

#[test]
fn filters_requests_and_structural_validation() {
    let suite = Suite::open(root()).unwrap();
    let by_tag = suite.clone().filter("unicode").unwrap();
    assert!(by_tag.cases().iter().any(|c| c.id == "t0001-unicode"));
    let by_name = suite.clone().filter("*Unicode*").unwrap();
    assert!(by_name.cases().iter().any(|c| c.id == "t0001-unicode"));
    assert!(suite.filter("no-such-case").unwrap().cases().is_empty());

    let mut case = small();
    case.requires = vec!["capability".into()];
    case.render.background = Some("#102030".into());
    case.render
        .settings
        .insert("shadows".into(), serde_json::json!(true));
    case.views = vec![view("default"), {
        let mut angled = view("angled");
        angled.camera = Some(Camera {
            projection: Projection::Perspective,
            eye: [0.0, 0.0, 12.0],
            target: [0.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            vertical_fov: Some(45.0),
            height: None,
        });
        angled
    }];
    let (dir, run_dir) = suite_of(&[&case]);
    let suite = Suite::open(dir.path()).unwrap();
    let other = tempfile::tempdir().unwrap();
    suite.prepare(&run_dir).unwrap();
    suite.prepare(other.path().join("run")).unwrap();
    assert_eq!(
        fs::read(run_dir.join("requests.json")).unwrap(),
        fs::read(other.path().join("run").join("requests.json")).unwrap()
    );
    let assigned = requests(&run_dir);
    let request = &assigned[0];
    assert_eq!(request.id, format!("{}.default", case.id));
    assert!(
        ["capability", "viewport", "background", "shadows"]
            .iter()
            .all(|token| request.requires.iter().any(|r| r == token))
    );
    let angled = assigned.iter().find(|r| r.id.ends_with(".angled")).unwrap();
    assert!(angled.requires.iter().any(|r| r == "perspective"));
    let camera = angled.camera.as_ref().unwrap();
    assert_eq!(camera.eye, [0.0, 0.0, 12.0]);
    assert_eq!(camera.target, [0.0, 0.0, 0.0]);
    assert_eq!(camera.up, [0.0, 1.0, 0.0]);
    assert_eq!(camera.vertical_fov, Some(45.0));
    let requests_text =
        String::from_utf8(fs::read(run_dir.join("requests.json")).unwrap()).unwrap();
    assert!(
        !requests_text.contains("expected"),
        "expectations stay out of requests"
    );

    let bad = |mutate: &dyn Fn(&mut TestCase)| {
        let mut case = small();
        mutate(&mut case);
        let (dir, _run) = suite_of(&[&case]);
        Suite::open(dir.path()).is_err()
    };
    assert!(bad(&|c| c.fixture = PathBuf::from("../escape.litematic")));
    assert!(bad(&|c| c.id = "bad id".into()));
    assert!(bad(&|c| {
        c.render.viewport = Some(Viewport {
            width: 20_000,
            height: 8,
        })
    }));
    assert!(bad(&|c| {
        c.views[0].camera = Some(Camera {
            projection: Projection::Perspective,
            eye: [0.0, 0.0, 12.0],
            target: [0.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            vertical_fov: Some(45.0),
            height: None,
        });
    }));
    // A changed plan pin is detected on reopen; no schematic bytes are touched.
    let mut plan = json(&run_dir.join("plan.json"));
    plan["cases"][0]["source"] = serde_json::json!({"sha256": "0".repeat(64)});
    fs::write(
        run_dir.join("plan.json"),
        serde_json::to_vec(&plan).unwrap(),
    )
    .unwrap();
    assert!(Run::open(&run_dir).is_err());
}

#[test]
fn goldens_are_copied_but_never_requested() {
    let mut case = small();
    case.views[0].golden = Some(Golden {
        image: PathBuf::from("goldens/capture.png"),
        minecraft_version: "1.21.1".into(),
        description: "test-only synthetic capture".into(),
    });
    let (dir, run_dir) = suite_of(&[&case]);
    let golden = dir.path().join("goldens/capture.png");
    fs::create_dir_all(golden.parent().unwrap()).unwrap();
    fs::write(&golden, png(2, 2)).unwrap();

    Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    assert_eq!(
        fs::read(run_dir.join("goldens/capture.png")).unwrap(),
        fs::read(&golden).unwrap()
    );
    let plan = String::from_utf8(fs::read(run_dir.join("plan.json")).unwrap()).unwrap();
    let requests = String::from_utf8(fs::read(run_dir.join("requests.json")).unwrap()).unwrap();
    assert!(plan.contains("minecraft_version"));
    assert!(!requests.contains("golden"));
    assert!(Run::open(&run_dir).is_ok());
    fs::remove_file(run_dir.join("goldens/capture.png")).unwrap();
    assert!(Run::open(&run_dir).is_err());
}

#[test]
fn restarts_and_cli_exit_codes() {
    let mut case = small();
    case.views = vec![view("one")];
    let (dir, run_dir) = suite_of(&[&case]);
    let suite = Suite::open(dir.path()).unwrap();
    assert!(
        suite.prepare(dir.path()).is_err(),
        "prepare needs a fresh dir"
    );
    let mut run = suite.prepare(&run_dir).unwrap();
    run.set_renderer(serde_json::json!({"name": "restart"}))
        .unwrap();
    submit_all(&run);
    assert_eq!(run.collect().unwrap().results.len(), 1);

    let persisted = json(&run_dir.join("results.json"));
    assert_eq!(
        persisted["renderer"],
        serde_json::json!({"name": "restart"})
    );
    assert_eq!(Run::open(&run_dir).unwrap().requests().len(), 1);
    assert!(
        Run::open(&run_dir).and_then(Run::collect).is_err(),
        "no overwrites"
    );

    let (suite_dir, out) = suite_of(&[&small()]);
    let prepared = cli(&[
        "prepare",
        suite_dir.path().to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
    ]);
    assert!(
        prepared.status.success(),
        "{}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    let assigned = requests(&out);
    let rows = assigned
        .iter()
        .map(|r| RenderResult::failure(r.id.clone(), Status::Error, "x"))
        .collect();
    write_results(&out, rows, serde_json::Value::Null);
    assert!(!cli(&["collect", out.to_str().unwrap()]).status.success());
    assert!(!cli(&["prepare"]).status.success());
    assert!(!cli(&["collect"]).status.success());
}

#[test]
fn submission_rejects_unknown_and_duplicate_ids() {
    let (dir, run_dir) = suite_of(&[&small()]);
    let run = Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    assert!(
        run.submit(RenderResult::failure("unknown", Status::Error, "x"))
            .is_err()
    );
    assert!(run.submit_png("unknown", &png(1, 1)).is_err());
    submit_all(&run);
    let id = requests(&run_dir)[0].id.clone();
    assert!(
        run.submit(RenderResult::success(id, PathBuf::from("images/x.png")))
            .is_err()
    );
    assert!(!run.collect().unwrap().has_failures());
}

#[test]
fn submit_png_refuses_to_replace_an_existing_output() {
    let (dir, run_dir) = suite_of(&[&small()]);
    let run = Suite::open(dir.path()).unwrap().prepare(&run_dir).unwrap();
    let assigned = requests(&run_dir)[0].clone();
    let output = run_dir.join(&assigned.output);
    fs::create_dir_all(output.parent().unwrap()).unwrap();
    let original = b"pre-existing bytes".to_vec();
    fs::write(&output, &original).unwrap();

    let (width, height) = dims(&assigned);
    assert!(run.submit_png(&assigned.id, &png(width, height)).is_err());
    assert_eq!(fs::read(&output).unwrap(), original);
}

#[test]
fn review_edits_only_successes_and_preserves_other_decisions() {
    let mut case = small();
    case.views = vec![view("a"), view("b"), view("c")];
    let (dir, out) = suite_of(&[&case]);
    let run = Suite::open(dir.path()).unwrap().prepare(&out).unwrap();
    let ids: Vec<_> = run.requests().iter().map(|r| r.id.clone()).collect();
    for id in &ids[..2] {
        run.submit_png(id, &png(8, 8)).unwrap();
    }
    run.submit(RenderResult::failure(
        &ids[2],
        Status::Unsupported,
        "camera",
    ))
    .unwrap();
    run.collect().unwrap();
    let manifest = fs::read(out.join("manifest.json")).unwrap();
    let review = |args: &[&str]| {
        let mut command = vec!["review", out.to_str().unwrap()];
        command.extend_from_slice(args);
        cli(&command)
    };
    assert_eq!(review(&["--check"]).status.code(), Some(1));
    assert!(
        review(&["--id", &ids[0], "--status", "fail", "--note", "missing β"])
            .status
            .success()
    );
    assert!(
        review(&["--id", &ids[1], "--status", "pass"])
            .status
            .success()
    );
    let path = out.join("review.json");
    let before = fs::read(&path).unwrap();
    assert_eq!(
        review(&["--id", &ids[2], "--status", "pass"]).status.code(),
        Some(1)
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(review(&["--check"]).status.code(), Some(1));
    assert!(
        review(&["--id", &ids[0], "--status", "pass"])
            .status
            .success()
    );
    assert!(review(&["--check"]).status.success());
    assert_eq!(json(&path)["reviews"][0]["notes"], "missing β");
    assert_eq!(fs::read(out.join("manifest.json")).unwrap(), manifest);
    let mut broken = json(&path);
    broken["reviews"].as_array_mut().unwrap().pop();
    fs::write(&path, broken.to_string()).unwrap();
    assert_eq!(review(&["--check"]).status.code(), Some(1));
}
