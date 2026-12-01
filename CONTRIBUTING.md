# Contributing

Thanks for your interest in improving `piecemeal`!

## Setup

This project uses [mise](https://mise.jdx.dev/) to manage tools (including `protoc`, which the conformance tests need)
and to run tasks.

1. [Install mise](https://mise.jdx.dev/getting-started.html)
2. Run `mise trust` in the repository root
3. Run `mise install`

## Repository layout

| Path | Purpose |
|------|---------|
| `piecemeal/` | Runtime library used by generated code (published) |
| `piecemeal-build/` | Code generator used from `build.rs` (published) |
| `piecemeal-conformance/` | Conformance tests comparing generated builders against `prost` (not published) |
| `piecemeal-bench/` | Benchmarks comparing `piecemeal` against `prost` on realistic messages (not published) |
| `examples/` | A complete example project: metrics encoded from application data, and streamed to a file (not published) |
| `fuzz/` | `cargo-fuzz` targets for the `.proto` parser and code generator (a separate workspace; not published) |

## Common tasks

| Command | What it does |
|---------|--------------|
| `mise run check` | The main CI checks, locally: formatting, clippy, tests, doctests, and generated code |
| `mise run test` | Unit, integration, and conformance tests (via `cargo nextest`) |
| `mise run test:doc` | Doctests, including the `piecemeal::docs` tutorial |
| `mise run doc` | Build docs the way docs.rs does (requires a nightly toolchain) |
| `mise run msrv` | Check that the published crates build on the minimum supported Rust version (1.88) |
| `mise run deny` / `mise run machete` | Check dependency licenses, advisories, and sources / unused dependencies |
| `mise run codegen` | Regenerate `piecemeal/src/docs/generated/` after changing codegen or `piecemeal/protos/docs/` |
| `mise run fmt` / `mise run lint` | Format / lint |
| `mise run bench` | All benchmarks: runtime micro-benchmarks and `piecemeal` vs. `prost` (extra args go to criterion, e.g. `-- --warm-up-time 1 --measurement-time 3`) |
| `mise run fuzz [parse\|codegen]` | Fuzz the parser (default) or the whole code generator for `FUZZ_SECONDS` (default 60) seconds |
| `mise run changelog` | Preview the changelog entry git-cliff would generate for the commits since the last release |

## Making changes

- **Codegen changes** usually change the generated tutorial code too. Run `mise run codegen` and commit the result.
  CI fails if the checked-in generated code is stale.
- **New protobuf features or bug fixes** should come with a conformance test: add a `.proto` under
  `piecemeal-conformance/protos/` and a test in `piecemeal-conformance/src/tests/` that encodes with `piecemeal` and
  decodes with `prost`.
- **Property tests** (`piecemeal-conformance/src/tests/property.rs`) generate random messages and compare
  `piecemeal`'s output with `prost`'s. They run 256 cases per test by default. Set `PROPTEST_CASES=10000` for a
  longer run. If one fails, proptest saves the failing case under `piecemeal-conformance/proptest-regressions/`. Commit
  that file along with the fix, so the case is replayed on every later run.
- **Fuzzing** needs a nightly toolchain and `cargo-fuzz` (`cargo install cargo-fuzz`). `mise run fuzz` seeds
  `fuzz/corpus/` with the conformance `.proto` files first, and `mise run fuzz:all` runs every target. Inputs that
  panic are saved under `fuzz/artifacts/<target>/`; reproduce one with `cargo +nightly fuzz run <target> <file>` (from
  `fuzz/`), then add it as a regression test in `piecemeal-build` along with the fix.
- **The README's code** is copied from the quick start in the `piecemeal` crate docs (`piecemeal/src/lib.rs`), where it
  runs as doctests. `piecemeal-conformance/tests/readme.rs` fails if a `rust`, `proto`, or `toml` block in `README.md`
  isn't an excerpt of a code block there, so change both together.
- **Commit messages** should follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`,
  `fix(parser):`, `docs:`, ...). The changelog is generated from them with `git-cliff`.

## Changelog

`CHANGELOG.md` follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). When a release is cut, its entry is
written in one of two ways:

- If `CHANGELOG.md` has a `## [Unreleased]` section, that section becomes the release's entry, as written. Use this for
  a hand-curated entry: run `mise run changelog` to see what git-cliff would generate, and edit it into the
  `[Unreleased]` section.
- Otherwise, git-cliff generates the entry from the commits since the last release.

## Releasing (maintainers)

`piecemeal` and `piecemeal-build` are released together and share a version. Releases are cut from `main`.

```sh
mise run release minor             # dry run: shows what would happen
mise run release minor --execute   # bump, update CHANGELOG.md, commit, tag, publish, push
mise run release --execute         # release the current version as-is (used for the first release, 0.1.0)
```

## License

By contributing, you agree that your contributions will be dual-licensed under the MIT and Apache-2.0 licenses, as
described in the README, without any additional terms or conditions.
