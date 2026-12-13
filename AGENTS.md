# AGENTS.md

File-based harness for black-box schematic rendering tests: `prepare` publishes requests, consumers render PNGs, `collect` validates. No renderer or fidelity assertion is built in; visual verdicts stay in `review.json`, not `manifest.json`.

- Checks: `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo check --locked`.
- Protocol, cases and coordinates: `docs/protocol.md`.
- Fixtures must be real Litematica exports; goldens genuine in-game captures. Never synthesize schematic bytes. Verify the shipped fixture with `bash generators/export-unicode.sh --verify`: it validates without replacing the fixture, reading `$HMCL_DIR/versions/1.19.4 Fabric Archive.zip`; `HMCL_DIR` defaults to `~/Minecraft/HMCL`. Needs Java 21, `jq` and `unzip`. No Minecraft assets in the repo.
