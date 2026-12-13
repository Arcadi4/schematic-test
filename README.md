# schematic-test

A Rust library and CLI for visual testing of Minecraft schematic renderers. You supply the renderer. The harness prepares inputs and collects PNGs with review criteria for a person or an agent. A valid PNG can still show the wrong scene.

## Try the Unicode case

From the repository root, prepare a fresh run with Cargo:

```sh
cargo run --locked -- prepare --filter unicode --output target/unicode-run
```

Read `target/unicode-run/requests.json`. For each request, render the copied fixture to the assigned output path and record the outcome in `results.json`. Resolve paths relative to the run directory. See the [protocol](docs/protocol.md) for a complete example and the Rust API.

```sh
cargo run --locked -- collect target/unicode-run
```

Compare the images with the expectations in `manifest.json`. Record visual verdicts in `review.json`. Use a new directory for the next run.

The [Unicode case](t/t0001-unicode.toml) uses a [Litematica export](fixtures/unicode.litematic) with printable ASCII and representative Unicode text. Running it requires neither Java nor Minecraft.
