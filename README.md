# schematic-test

A Rust library and CLI for visual testing of Minecraft schematic renderers. You supply the renderer. The harness prepares inputs and collects PNGs with review criteria for a person or an agent. A valid PNG can still show the wrong scene.

## Try the Unicode case

From the repository root, prepare a fresh run. Use `runs/<experiment>/<renderer>` to keep comparable outputs together outside Cargo's build directory. For an installed CLI, run `cargo install --locked --path .` and replace `cargo run --locked --` with `schematic-test`.

```sh
run=runs/unicode-01/preview
cargo run --locked -- prepare --filter unicode --output "$run"
```

Choose one consumer path:

- **File protocol:** Read `$run/requests.json`. Render each copied fixture to its assigned PNG and write `$run/results.json`. Resolve paths relative to the run. Then run `cargo run --locked -- collect "$run"`.
- **Rust example:** Run `cargo run --locked --example consumer -- "$run" /path/to/renderer`. The [example](examples/consumer.rs) calls your executable once per view from the run directory. It passes one JSON request as the first argument. Write PNG bytes to stdout and logs to stderr. Exit 0 for success, 3 for an unsupported requirement, or another nonzero code for an error. The example collects the run itself. For an in-process renderer, replace the process call with your rendering function.

See the [protocol](docs/protocol.md) for request and result examples, camera coordinates and suggested framing.

Compare the PNG at native resolution with `manifest.json` and `$run/generators/unicode.txt`. Each group of four lines belongs to one sign. For example, if supported Greek glyphs are missing:

```sh
cargo run --locked -- review "$run" --id t0001-unicode.front --status fail --note "Greek text missing in row 3"
cargo run --locked -- review "$run"
```

`review "$run" --check` requires at least one successful image and a `pass` verdict for every successful image. It does not replace the execution check. Use a new directory for the next run.

The [Unicode case](t/t0001-unicode.toml) uses a [Litematica export](fixtures/unicode.litematic) with printable ASCII and representative Unicode text. Running it requires neither Java nor Minecraft.

The run includes the original layout as a review attachment. To check the text against the exported schematic, run `bash generators/export-unicode.sh --verify` with Java 21 and the HMCL archive.
