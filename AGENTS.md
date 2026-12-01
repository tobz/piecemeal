# AGENTS.md

## Project overview

Piecemeal encodes Protocol Buffers messages **incrementally**: `piecemeal-build` generates a builder for each message,
with one method per field, and each method writes its field straight into a scratch buffer. Users don't fill in message
structs first. Nested messages, repeated fields, maps, and oneofs are written through closures, and anything a failing
closure wrote is rolled back.

**Key constraints:**

- **Encode-only.** There is no deserialization, and there are no message structs. Generated message types are unit
  structs that only name the message type.
- **The top-level message is buffered.** Builders write into a `ScratchWriter`, which records where each embedded
  message starts and ends. `finish` / `finish_length_delimited` then copy the result to the output, inserting the
  length prefixes.
- **Lockstep versions.** Generated code uses `piecemeal::__private`, which is `#[doc(hidden)]` and not public API.
  `piecemeal` and `piecemeal-build` always share a version. The workspace pins them to each other exactly (`=0.1.0`),
  and generated code calls `assert_generated_by::<MAJOR, MINOR>()`. Both sides derive `MAJOR.MINOR` from their own
  crate version, so a version bump needs no code change.
- **MSRV 1.88** for `piecemeal` and `piecemeal-build`, edition 2024. Check with `mise run msrv`.
- **License:** MIT OR Apache-2.0. `piecemeal-build` contains code derived from quick-protobuf (MIT), described in
  `LICENSE-quick-protobuf`.

## Workspace

| Path | Published | Purpose |
|------|-----------|---------|
| `piecemeal/` | yes | Runtime library used by generated code, plus the `docs` tutorial module |
| `piecemeal-build/` | yes | `.proto` parser and code generator, used from `build.rs` |
| `piecemeal-conformance/` | no | Tests: encodes with `piecemeal`, decodes and compares with `prost`. Covers conformance, byte-exact edge values, proptest differential tests, invalid-proto errors, strict-lint compile checks, and the README sync check. Also hosts `examples/generate_docs.rs`, which `mise run codegen` uses to regenerate the tutorial's generated code |
| `piecemeal-bench/` | no | Criterion benchmarks, `piecemeal` vs `prost`, on realistic workloads (see its README) |
| `examples/` | no | A complete example project: metrics encoded from app data, a single payload, and a length-delimited file stream |
| `fuzz/` | no | `cargo-fuzz` targets `parse` and `codegen`. A **separate workspace** (excluded from the root), which needs nightly |

Unpublished crates have `publish = false` and `[package.metadata.release] release = false`.

## Key files

### Runtime (`piecemeal/src/`)

- `lib.rs`: crate docs, including the quick start that `README.md` mirrors (see below), the feature table, and the
  versioning and MSRV policy. Re-exports the public types.
- `private.rs` (mounted as `#[doc(hidden)] pub mod __private`): the **only** surface generated code uses
  (`write_field`, `write_repeated`, `write_map`, `write_message_field`, `finish`, `assert_generated_by`, the marker
  types, ...). Changing it means regenerating code, and it is the reason for the lockstep versions.
- `builder.rs`: `RepeatedBuilder` (`add`, `add_many`, `add_many_mapped`), `GenericMapBuilder`, and
  `MessageMapBuilder`, which are handed to field closures.
- `types.rs`: the sealed `ProtobufType` / `ProtobufValue` traits, the marker types in `types::protobuf` (`Varint<T>`,
  `Str`, `Bytes`, `Float`, `Double`, `Enum<E>`, ...), the `Enumeration` trait, `UnknownEnumValue`, and `MapKey`. Uses a
  lot of macros.
- `encoding.rs`: low-level wire encoding (varints, tags, the `Encoder` trait). Internal.
- `helpers.rs`: field-level helpers. Internal.
- `io/scratch.rs`: `ScratchBuffer` (pluggable storage) and `ScratchWriter` (`new`, `with_capacity`, `reset`,
  `is_empty`, `get_ref`, `into_inner`; snapshot and rollback are internal).
- `io/writer.rs`: the sealed `Writer` output trait, with a blanket implementation for every `std::io::Write`.
- `docs/`: the tutorial (`getting_started`, `scalar_fields`, `nested_messages`, `repeated_fields`, `maps`, `enums`,
  `oneofs`, `streaming`, `generated_code`). It is compiled under `cfg(docsrs)` or the internal `__docs` feature.
  `docs/generated/*.rs` is **checked-in generated code**, produced from `piecemeal/protos/docs/*.proto`.
- `benches/`: `intrinsics` (encoding primitives) and `scratch` (`ScratchWriter`).

### Code generation (`piecemeal-build/src/`)

- `lib.rs`: crate docs (usage, the configuration table, output layout, naming rules) and re-exports.
- `config.rs`: `ConfigBuilder` (`input_files`, `include_paths`, `output_dir`, `cargo_output_dir`,
  `emit_rerun_if_changed`, `crate_path`, `compile`). Handles the output directory: `OUT_DIR` by default, deterministic
  output, pruning stale files using the `.piecemeal-files` manifest, and `cargo:rerun-if-changed` for every file read.
  Also contains many codegen unit tests.
- `parser.rs`: the nom 8 `.proto` parser. It rejects editions and groups, and parses but ignores extensions and
  services.
- `types.rs`: the proto AST, validation (field numbers, reserved names and numbers, map keys, enum rules, defaults),
  type resolution across imports, recursion handling, and Rust code emission.
- `comments.rs`: extracts leading `.proto` comments, which become rustdoc on the generated items.
- `keywords.rs`: maps `.proto` names to valid, non-colliding Rust identifiers (`r#` raw identifiers, `_` suffixes, and
  names reserved by the builder API).
- `errors.rs`: the structured `Error` type (with file, line, and column for parse errors).
- `__fuzz.rs`: entry points for `fuzz/` (behind the internal `__fuzz` feature).
- `tests/cargo_output_dir_*.rs`: integration tests for how the output directory is resolved and overwritten.

## Protobuf feature support

| Feature | Status |
|---------|--------|
| proto2 and proto3; all scalar types | Supported |
| Nested, imported (incl. `import public`), and recursive messages | Supported |
| Enums: open, closed, `allow_alias` | Supported (`#[repr(i32)]`, `TryFrom<i32>`, `as_str_name`, `from_str_name`) |
| Repeated fields, packed and unpacked | Supported (proto3 packs by default; `[packed = ...]` is honored) |
| Maps with scalar, enum, or message values | Supported |
| `oneof` (including message members) | Supported |
| `optional`, `required`, `[default = ...]` | Supported. `required` isn't checked, and defaults are validated |
| Well-known types | Not bundled: users add their `.proto` files |
| Extensions, services | Parsed, no code generated |
| Editions, groups | Rejected with an error |
| Deserialization | Not supported (by design) |

If you change this table, keep it in sync with the tables in `README.md` and `piecemeal/src/lib.rs`.

## Generated code pattern

```rust
// build.rs
piecemeal_build::ConfigBuilder::new()
    .input_files(&["protos/tutorial.proto"])
    .include_paths(&["protos"])
    .compile()?;

// src/lib.rs
pub mod protos { include!(concat!(env!("OUT_DIR"), "/mod.rs")); }

// usage
let mut scratch = ScratchWriter::new(Vec::new());
let mut greeting = GreetingBuilder::new(&mut scratch);
greeting
    .message("Hi")?                                        // scalar: value directly, strings and bytes borrowed
    .sender(|sender| { sender.name("Alice")?; Ok(()) })?;  // embedded message: closure
// repeated: `field(|r| r.add_many(...))`; repeated message: `add_field(|m| ...)`;
// map: `field(|m| m.write_entry(k, v))`; oneof: `field(|o| o.member(...))` (consumes `o`)
greeting.finish(&mut output)?;                             // or `finish_length_delimited`
```

## Development commands

Tools (`protoc`, cargo-nextest, cargo-release, git-cliff, cargo-deny, ...) are managed by [mise](https://mise.jdx.dev/).
Run `mise install` first.

| Task | What it does |
|------|--------------|
| `mise run build` | `cargo build --workspace --all-targets` |
| `mise run test` | `cargo nextest run --workspace` (unit, integration, conformance, and property tests) |
| `mise run test:doc` | Doctests, including the tutorial (`--features piecemeal/__docs`) |
| `mise run lint` | `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| `mise run fmt` / `fmt:check` | `cargo fmt --all` (with `-- --check`) |
| `mise run doc` | Builds docs the way docs.rs does (nightly, `--cfg docsrs -D warnings`) |
| `mise run msrv` | `cargo +1.88 check -p piecemeal -p piecemeal-build` |
| `mise run deny` / `machete` | Checks dependency licenses and advisories, and unused dependencies |
| `mise run codegen` / `codegen:check` | Regenerates the tutorial's generated code, or checks it is up to date |
| `mise run check` | fmt:check + lint + test + test:doc + codegen:check |
| `mise run bench` | Runtime micro-benchmarks plus `piecemeal` vs `prost` |
| `mise run fuzz [parse\|codegen]` / `fuzz:all` | Fuzzing (nightly + `cargo-fuzz`). `FUZZ_SECONDS` defaults to 60 |
| `mise run coverage` | `cargo llvm-cov` report |
| `mise run changelog` | Previews git-cliff's entry for the commits since the last release |
| `mise run publish:dry-run` | `cargo publish --workspace --dry-run` |
| `mise run release <level> [--execute]` | Lockstep release, which is a dry run unless `--execute` is given |

Before finishing a change, run `mise run check`, plus `mise run doc`, `mise run msrv`, and `mise run deny` if you
touched docs, dependencies, or anything used by the published crates.

## Workflows

- **Codegen changes:** after changing `piecemeal-build` output, or anything in `piecemeal/protos/docs/`, run
  `mise run codegen` and commit the regenerated `piecemeal/src/docs/generated/`. The output must be stable (running it
  twice changes nothing), and CI runs `codegen:check`. New `.proto` files for the tutorial must also be added to
  `piecemeal-conformance/examples/generate_docs.rs` and re-exported from `piecemeal/src/docs/mod.rs`.
- **New features and bug fixes:** add a `.proto` under `piecemeal-conformance/protos/<area>/` (it is picked up by the
  conformance `build.rs`, validated with `protoc`, and compiled with both `piecemeal-build` and `prost-build`), plus a
  test in `piecemeal-conformance/src/tests/` that encodes with `piecemeal` and decodes with `prost`. Protos that should
  be rejected go in `protos/invalid/` or `protos/unsupported/`.
- **README:** every `rust`/`proto`/`toml` block in `README.md` must be an excerpt of a code block in the
  `piecemeal/src/lib.rs` docs, where it runs as a doctest. `piecemeal-conformance/tests/readme.rs` enforces this, so
  change both together.
- **Docs:** `#![deny(missing_docs)]` applies to `piecemeal`. Prefer runnable doctests that assert exact bytes. Tutorial
  doctests use `piecemeal::docs::{tutorial, blog, legacy}`.
- **Commits:** use Conventional Commits (`feat:`, `fix(parser):`, ...). git-cliff builds the changelog from them.

## Release process

`release.toml` configures cargo-release (`shared-version`, a single consolidated commit `chore: release X`, tag `vX`,
only from `main`). `mise run release <level|version>` runs `check` and `publish:dry-run`, then `cargo release`. It is a
dry run unless `--execute` is passed. The pre-release hook runs `mise run changelog:release <version>`:

- If `CHANGELOG.md` has a hand-written `## [Unreleased]` section, that section is renamed to `## [X] - date`.
- Otherwise, git-cliff generates the entry from the commits since the last tag, and prepends it below the header
  (`--prepend`).

The hook runs once per released crate, and during dry runs (`DRY_RUN=true`). So the task is idempotent, and it doesn't
change anything in a dry run. The first release is `mise run release 0.1.0 --execute`, which uses the curated
`[Unreleased]` entry.
