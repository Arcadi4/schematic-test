# Schematic test protocol (v1)

This crate defines a file-based contract. It does not ship a renderer and does not judge image fidelity. A suite author writes cases; `prepare` copies inputs and publishes render requests; a file consumer writes PNGs and results; `collect` checks the protocol, then writes a manifest and a review stub. Humans or agents make the final fidelity decision.

`version` is `1` in every versioned JSON file: `plan.json`, `requests.json`, `results.json`, `manifest.json`, and `review.json`. A different version is an error.

## File roles

| Run file | Written by | Read by | Role |
| --- | --- | --- | --- |
| `plan.json` | `prepare` | Reviewers and `collect` | Human-facing cases, expectations and pinned fixture hashes; not a renderer input. |
| `requests.json` | `prepare` | Renderer consumer and `collect` | The only renderer input: one self-contained request per view. |
| `fixtures/unicode.litematic` | `prepare` copies from the suite | Renderer consumer and `collect` | Real Litematica schematic bytes, pinned by `source.sha256`. |
| `attachments/*`, `generators/*` (optional) | `prepare` copies selected files | Reviewer | Case reference files, such as a text layout. |
| `goldens/*.png` (optional) | `prepare` copies from the suite | Reviewer and `collect` | Minecraft reference capture; metadata only in plan and manifest; not a renderer input. |
| `images/*.png` | Renderer consumer | `collect` and reviewer | Rendered PNG at the path assigned by its request. |
| `results.json` | Renderer consumer, or `collect` for native submissions | `collect` | Statuses, image paths and diagnostics for each request. |
| `manifest.json` | `collect` | Reviewers | Collected cases and results in request order. |
| `review.json` | `collect`; reviewers edit status and notes | Reviewers | Per-image fidelity decisions; not read by `collect`. |

Suite inputs are `t/*.toml` case definitions plus `fixtures/` and optional `goldens/`. `generators/ExportUnicode.java` writes the shipped fixture through Litematica mod code with real mod jars; no script hand-writes schematic bytes. Do not synthesize schematic bytes.

Commands:

```text
schematic-test prepare SUITE --output RUN [--filter GLOB]
schematic-test collect RUN
schematic-test review RUN [--check | --id CASE.VIEW --status STATUS [--note TEXT]]
```

`prepare` creates `RUN`. The consumer reads `RUN/requests.json`, writes each assigned PNG under `RUN/images/`, and writes `RUN/results.json`. `collect` reads those files and writes `manifest.json` and `review.json`.

## Paths and preparation constraints

Every path in the JSON files is relative to the run directory. Use portable normal paths: no absolute prefix, no `..`, no `.` or empty component, no backslash, and no traversal through a symlink. A request's output is exactly `images/{id}.png`.

`plan.json`, source metadata and golden metadata are not renderer inputs. The consumer reads only `requests.json`.

A case in `t/*.toml` requires `id`, `name`, `fixture`, and `[expect]`. The expectation requires `intent`, `scene`, and `expected`; `failure_indicators` and `allowed_variation` default to empty. Optional case fields are `tags`, `requires`, `[render]`, `[[views]]`, and `[source]`. Case IDs and view names must match `[a-zA-Z0-9_-]+` and be unique case-insensitively. `fixture` must be a normal relative path under `fixtures/`; a golden image must be a normal `.png` path under `goldens/` with a nonblank `minecraft_version` and `description`. `source.sha256`, when present, pins the fixture bytes. Unknown fields are rejected, except free-form keys inside `[render.settings]` and `[source]`.

Use a top-level `attachments = ["attachments/reference.txt"]` to include reviewer inputs. Each path must name a regular file under `attachments/` or `generators/` without symlinks. Preparation copies shared files once at their original relative paths. Reopening checks their presence, not their contents. Only the plan and manifest list them. Renderers do not need to interpret these files.

`--filter GLOB` matches case ids, names, and tags. An invalid glob or a filter that selects no cases fails before a run is created. Cases are sorted by id, and one request is generated per view in order. A case with no views gets one view named `default`; the request id is `case.view`.

Optional `[render]` fields are `viewport` with `width` and `height` in pixels, `background` as a free-form string such as a hex colour, and `settings`. Viewport dimensions must be 1..=16384 per side and at most 64,000,000 pixels. The shipped case has no viewport and no camera.

The optional request-level `camera` object has `projection` as the string `perspective` or `orthographic`, plus `eye`, `target`, and `up` as `[x, y, z]` floating-point arrays whose integer values are block centres. Axes are `+x` east, `+y` up, and `+z` south. A perspective camera also has `vertical_fov` in degrees and must not set `height`; an orthographic camera has `height` in vertical blocks and must not set `vertical_fov`. A camera-less request omits `camera`.

Each `settings` key is a capability the consumer must honor. The request's `requires` list contains explicit case requirements plus `viewport`, `background`, each settings key, and the camera projection when present.

`prepare` requires an output directory that does not exist. It copies each selected fixture and golden into the run, verifies `source.sha256`, and writes new `plan.json` and `requests.json`. Reopening a run checks those files, checks that requests match the plan, verifies fixture hashes, and validates copied goldens.

## `requests.json`

Exact form for the shipped `t0001-unicode.front` view. The case defines `render.settings.view_from = "south"` and no fixed viewport or camera:

```json
{
  "version": 1,
  "requests": [
    {
      "id": "t0001-unicode.front",
      "fixture": "fixtures/unicode.litematic",
      "output": "images/t0001-unicode.front.png",
      "requires": [
        "view_from"
      ],
      "render": {
        "settings": {
          "view_from": "south"
        }
      }
    }
  ]
}
```

`view_from = "south"` on a camera-less view asks for an upright, face-on image from +Z toward -Z. The consumer chooses its own framing, projection, and size unless the case constrains them. A consumer that does not recognize a settings key should report `unsupported` for that request. Requests contain no expectations, goldens, or evaluator instructions.

For other cardinal directions, use the same convention: the named side is the eye position relative to the scene, not the direction of the gaze. For `north`, `east`, and `west`, offset the eye along -Z, +X, and -X respectively. Target the scene centre with +Y up and fit the full bounds at the output aspect ratio. Report `unsupported` for an unrecognized direction.

For example, centre the Unicode wall at `[3.5, 3.5, 0.5]`. For an orthographic square view, try eye `[3.5, 3.5, 12]`, that centre as target, up `[0, 1, 0]`, and height 9 blocks. A 2048 × 2048 image leaves room to inspect the text at native resolution. These are suggestions, not requirements. Record the actual `camera`, `viewport`, `resource_pack` and `asset_version` in result `diagnostics` when available.

## `results.json`

The consumer writes one result per request. Exact successful result for the request above:

```json
{
  "version": 1,
  "renderer": null,
  "results": [
    {
      "id": "t0001-unicode.front",
      "status": "success",
      "image": "images/t0001-unicode.front.png",
      "diagnostics": null
    }
  ]
}
```

`version`, `results`, each `id`, and each `status` are required. `renderer` is free-form renderer metadata and defaults to `null`. `image` is allowed only for `success` and must equal that request's `output`. `message` is a human-readable reason for a non-success outcome; omit or set it to `null` for success. `duration_ms` is renderer-reported wall-clock milliseconds. `diagnostics` is free-form JSON and defaults to `null`. A consumer may omit fields that have defaults; the example shows the serialized library form.

Statuses are `success`, `error`, `timeout`, `crash`, and `unsupported`. Use `unsupported` for a missing capability, with a message. It is recorded but is not a failure. `error`, `timeout`, and `crash` are failures.

## Collection, review, and exit behavior

`collect` rejects `results.json` if its version is not 1, a result id is unknown or duplicated, a non-success result carries an image, or the file is not a regular file. A missing result becomes an ordinary `error` with message `missing result`. A `success` whose image is missing, is not the assigned path, uses symlinks, or is not a fully decodable, non-animated PNG becomes an `error` with an `invalid image: ...` message. When the request sets a viewport, the PNG must match those dimensions. Images and goldens share the dimension limits above.

`manifest.json` contains `version`, the renderer metadata from `results.json`, the cases from `plan.json`, and results in request order, including synthesized errors. `review.json` contains one entry per successful result, with status `pending`:

```json
{
  "version": 1,
  "reviews": [
    {
      "id": "t0001-unicode.front",
      "status": "pending"
    }
  ]
}
```

Each review entry has `id` and `status`. Reviewers change `status` to `pass`, `fail`, or `inconclusive`, and may add notes. `collect` does not read `review.json` and makes no fidelity assertion. Goldens are never compared automatically.

`review RUN` lists the decisions. Use `--id CASE.VIEW --status pending|pass|fail|inconclusive` to update one. `--note TEXT` replaces its `notes` field. Omit it to retain the existing note. The command checks the review IDs against successful manifest results and replaces only `review.json` atomically. `review RUN --check` exits 0 only for a nonempty queue of all passes. It does not check execution failures. Use the `collect` exit code separately.

Invalid CLI syntax exits 2. `prepare` and `collect` exit 0 on success and 1 on runtime errors. `collect` exits 0 when all results are `success` or `unsupported`, and 1 when any result is `error`, `timeout`, or `crash` or when collection itself fails. It prints success, failed, and unsupported counts.

Preparation and collection never overwrite files. `prepare` refuses an existing output directory. `collect` refuses to run if `manifest.json` or `review.json` exists. `submit_png` refuses to replace an existing image. When `results.json` already exists, native submissions are disabled and the external file is read as-is.

## Optional Minecraft golden

The shipped case has no golden. To add one, place this `[views.golden]` table inside the existing `[[views]]` block named `front` in `t/t0001-unicode.toml`:

```toml
[views.golden]
image = "goldens/front-minecraft.png"
minecraft_version = "1.21.1"
description = "Creative view, default resource pack, noon, no mipmaps"
```

Use a PNG captured directly in Minecraft with real game settings. `prepare` copies it into the run and validates it; the plan and manifest carry its metadata; the request omits it. The reviewer compares it with the rendered image manually.

## Rust equivalent

The library exposes the same flow. Use `Suite::open(root)`, optional `Suite::filter(glob)`, and `Suite::prepare(dir)`. Iterate `Run::requests()`, then call `Run::submit(RenderResult::success(id, output))` for each produced image or `Run::submit_png(id, bytes)` to write the image and submit at once. `Run::set_renderer(metadata)` records renderer metadata. Native submissions and metadata stay in memory on the same `Run` instance until `collect` writes `results.json` once; for file-based collection, use `Run::open(dir)` to load existing results. `Run::collect()` returns a `Report`, and `Report::has_failures()` matches the CLI exit rule. `RenderResult::failure(id, Status::Unsupported, message)` records a capability gap without failing the run.
