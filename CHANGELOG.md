# Changelog

All notable changes to `piecemeal` and `piecemeal-build` are documented in this file. Both crates are released in
lockstep and share a version number.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-01

The initial release of `piecemeal`, which builds Protocol Buffers messages incrementally, one field at a time, and its
code generator, `piecemeal-build`. Both crates are encode-only, and licensed under MIT OR Apache-2.0. The minimum
supported Rust version is 1.88.

### Added

#### `piecemeal-build`

- Code generation from `build.rs` with `ConfigBuilder`, using a built-in `.proto` parser, so `protoc` isn't needed.
  Options: `input_files`, `include_paths`, `output_dir`, `cargo_output_dir`, `emit_rerun_if_changed`, and
  `crate_path`.
- Support for `proto2` and `proto3`: every scalar type, nested, imported (including `import public`), and recursive
  messages, enums (open, closed, and with `allow_alias`), repeated fields (packed and unpacked, following each syntax's
  default and `[packed = …]`), maps with scalar, enum, or message values, `oneof`, `optional`, `required`, and
  `[default = …]` (which is validated).
- Code is written to `$OUT_DIR` by default, as a `mod.rs` plus one module per package. Output is deterministic, and
  stale generated files are removed from the output directory. Cargo is told to rerun the build script whenever an input
  or imported `.proto` file changes.
- `.proto` comments are carried over into the generated documentation.
- `.proto` names that clash with Rust keywords or with the generated API are escaped (with `r#` or a trailing `_`).
- A structured `Error` type, which gives the file, line, and column for errors in `.proto` files. Its `Debug` output
  is the same readable message as its `Display` output, so returning it from a build script's `main` prints that.
- Import cycles, and fields using types from imported files that aren't input files, are reported as errors. Each
  imported file is only parsed once per compilation.
- Editions and groups are rejected with an error. Extensions and services are parsed, and ignored.

#### Generated code

- A builder for each message (`PersonBuilder` for `Person`), with one method per field. Each method encodes the field
  as soon as it is called. String and bytes fields can be borrowed, from `&str`, `String`, `&[u8]`, `Vec<u8>`, and
  similar types.
- Embedded messages, repeated fields, maps, and oneofs are written by closures. If a closure returns an error,
  everything it wrote is rolled back, and the parent builder remains usable. Each call to a packed repeated field's
  method writes all of its elements as a single packed record.
- Oneof builders are consumed by setting a member, so a closure can set at most one member, which is checked at compile
  time.
- `finish` and `finish_length_delimited` write the finished top-level message to any `std::io::Write`.
- Enums are generated as `#[repr(i32)]` Rust enums, with `Default`, `TryFrom<i32>` (failing with `UnknownEnumValue`),
  `as_str_name`, and `from_str_name`.
- A compile-time check that the generated code matches the version of `piecemeal` it is compiled against.

#### `piecemeal`

- `ScratchWriter`, which buffers the top-level message while it is being built, and inserts the lengths of embedded
  messages when it is finished. It can be reused for many messages, so its buffer is only allocated once. Its storage is
  pluggable, through the `ScratchBuffer` trait.
- `RepeatedBuilder` (`add`, `add_many`, `add_many_mapped`), `GenericMapBuilder`, and `MessageMapBuilder`, which are
  given to the closures that write repeated and map fields.
- Marker types in `types::protobuf` (`Varint`, `Str`, `Bytes`, `Enum`, …), which name the Protocol Buffers type of a
  repeated or map field, and determine which Rust types it accepts.
- The `Enumeration` trait and `UnknownEnumValue` error, used by generated enums.
- A guide to the generated builders, with tested examples, in the `piecemeal::docs` module.
