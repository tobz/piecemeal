//! Code generation for [`piecemeal`](https://docs.rs/piecemeal): turns `.proto` files into incremental, builder-style
//! Protocol Buffers encoders, from a build script.
//!
//! `piecemeal-build` parses `.proto` files itself, so it doesn't need `protoc` (or any other tool) to be installed. The
//! generated code only encodes messages, and depends on the `piecemeal` runtime crate. See the [`piecemeal`
//! documentation](https://docs.rs/piecemeal) for a guide to using the generated builders.
//!
//! # Usage
//!
//! Add both crates to `Cargo.toml`, with **the same version** (see [Versioning](#versioning)):
//!
//! ```toml
//! [dependencies]
//! piecemeal = "0.1"
//!
//! [build-dependencies]
//! piecemeal-build = "0.1"
//! ```
//!
//! Then, in `build.rs`, list the `.proto` files to generate code for, and where to find the files they import. Paths
//! are relative to the package's root directory (where `Cargo.toml` is), as that's where Cargo runs build scripts:
//!
//! ```no_run
//! // build.rs
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     piecemeal_build::ConfigBuilder::new()
//!         // Every file to generate code for. This must include every file defining a type that the generated code
//!         // uses: code is only generated for these files, not for the files they import.
//!         .input_files(&["protos/metrics/v1/metrics.proto", "protos/common.proto"])
//!         // Where to look for imported files (in addition to the current directory, and the importing file's own
//!         // directory).
//!         .include_paths(&["protos"])
//!         // Optional: write to `$OUT_DIR/protos`, rather than to `$OUT_DIR` itself.
//!         .cargo_output_dir("protos")?
//!         .compile()?;
//!     Ok(())
//! }
//! ```
//!
//! [`compile`](ConfigBuilder::compile) writes a `mod.rs` file to the output directory, declaring a module for each
//! package. Include it in your crate wherever you want the generated modules to live:
//!
//! ```ignore
//! // src/lib.rs
//! pub mod protos {
//!     include!(concat!(env!("OUT_DIR"), "/protos/mod.rs"));
//! }
//!
//! use protos::metrics::v1::MetricPayloadBuilder;
//! ```
//!
//! If code generation fails, `compile` returns an [`Error`] describing the problem, which is printed when `main`
//! returns it, failing the build. Errors in `.proto` files report the file, line, and column, as in
//! ``protos/common.proto:5:1: expected `;`, found `}` ``. See [`Error`] for every kind of error.
//!
//! # Configuration
//!
//! [`ConfigBuilder`] has these options:
//!
//! | Method                                                         | Default                     | Purpose                                                  |
//! |----------------------------------------------------------------|-----------------------------|----------------------------------------------------------|
//! | [`input_files`](ConfigBuilder::input_files)                    | (required)                  | The `.proto` files to generate code for.                 |
//! | [`include_paths`](ConfigBuilder::include_paths)                | `.`                         | Directories to search for imported files.                |
//! | [`output_dir`](ConfigBuilder::output_dir)                      | `$OUT_DIR`                  | Where to write the generated code.                       |
//! | [`cargo_output_dir`](ConfigBuilder::cargo_output_dir)          | `$OUT_DIR`                  | Like `output_dir`, but relative to `$OUT_DIR`.           |
//! | [`emit_rerun_if_changed`](ConfigBuilder::emit_rerun_if_changed) | `true` in build scripts     | Whether to tell Cargo which `.proto` files were read.    |
//! | [`crate_path`](ConfigBuilder::crate_path)                      | `::piecemeal`               | The path generated code uses for the `piecemeal` crate.  |
//!
//! Imports are resolved by looking for the imported path in each include path, in order, then in the current
//! directory, and finally relative to the importing file's directory.
//!
//! # Output
//!
//! Code is generated for each `.proto` package (all the input files with the same package share a module), and for
//! each input file without a package (in a module named after the file). Each package becomes a module nested
//! according to its dotted name, and so a file in the output directory. For the input files
//!
//! - `metrics.proto`, with `package metrics.v1;`
//! - `orders.proto`, with `package shop.orders;`
//! - `cart.proto`, with `package shop;`
//! - `common_types.proto`, with no package
//!
//! the output directory holds:
//!
//! ```text
//! .piecemeal-files    the list of files generated here (see below)
//! mod.rs              declares the modules `common_types`, `metrics`, and `shop`
//! common_types.rs     the module `common_types`
//! metrics/mod.rs      the module `metrics` (it has no definitions, so it only declares `v1`)
//! metrics/v1.rs       the module `metrics::v1`
//! shop/mod.rs         the module `shop`, which also declares `orders`
//! shop/orders.rs      the module `shop::orders`
//! ```
//!
//! Within a package's module, each message `Foo` gets a builder type `FooBuilder` (and a data-less type `Foo` naming
//! it), each enum gets a Rust enum, and the types nested in a message `Foo` are in a submodule `foo`. Every item is
//! documented, including with the comments preceding its definition in the `.proto` file, and the generated code
//! compiles without warnings even with strict lints (such as `#![deny(missing_docs)]`).
//!
//! The output directory is owned by `compile`, which leaves it in the same state whatever it held before:
//!
//! - The generated code depends only on the input files, byte for byte, and files whose contents are unchanged
//!   aren't rewritten (so Cargo doesn't rebuild the crate needlessly).
//! - Generated files that are no longer generated (because a package or file was removed or renamed) are deleted.
//!   `compile` records the files it generates in `.piecemeal-files`, and only ever deletes files listed there that
//!   still start with the generated-code header, so hand-written files are never deleted.
//!
//! So separate calls to `compile` (for example, with different options) must write to separate output directories.
//!
//! # Rebuilding
//!
//! When run from a build script (that is, when the `OUT_DIR` environment variable is set), `compile` prints a
//! `cargo:rerun-if-changed` instruction for every `.proto` file it read, including imported ones, so that Cargo reruns
//! the build script when any of them changes. Once a build script prints any `rerun-if-changed` instruction, Cargo
//! *only* reruns it when one of the listed files (or the build script itself) changes, so if the build script reads
//! other files too, print `rerun-if-changed` instructions for them as well. This can be turned off with
//! [`emit_rerun_if_changed`](ConfigBuilder::emit_rerun_if_changed).
//!
//! # Naming
//!
//! Names from `.proto` files are converted into Rust names as follows:
//!
//! | `.proto` definition                       | Rust item                                                           |
//! |-------------------------------------------|---------------------------------------------------------------------|
//! | `package shop.orders;`                    | module `shop::orders` (each segment `snake_case`)                   |
//! | file `CommonTypes.proto` with no package  | module `common_types`                                               |
//! | `message LineItem`                        | `LineItemBuilder`, and `LineItem`                                   |
//! | types nested in `message LineItem`        | module `line_item`                                                  |
//! | `enum State { NEW = 0; }`                 | `enum State { NEW = 0 }`: names are kept as written                 |
//! | field `string skuCode = 1;`               | method `sku_code(value)`                                            |
//! | field `LineItem item = 1;`                | method `item(\|builder\| ..)`                                         |
//! | field `repeated LineItem items = 1;`      | method `add_items(\|builder\| ..)`, called once per message           |
//! | field `repeated int64 ids = 1;`           | method `ids(\|repeated\| ..)`, given a `RepeatedBuilder`              |
//! | field `map<string, int32> counts = 1;`    | method `counts(\|map\| ..)`, given a `GenericMapBuilder`              |
//! | field `map<string, LineItem> items = 1;`  | method `items(\|map\| ..)`, given a `MessageMapBuilder`               |
//! | `oneof choice` in `message LineItem`      | method `choice(\|oneof\| ..)`, given a `LineItemChoiceOneOfBuilder`    |
//!
//! Names that aren't valid Rust identifiers are adjusted:
//!
//! - Rust keywords (of any edition) become raw identifiers, as for the method `r#type` for a field `type`. Keywords
//!   that can't be raw identifiers (`self`, `Self`, `super`, `crate`) get a trailing underscore instead (`self_`), as
//!   do keywords used as module names (the package `foo.type` is the module `foo::type_`, in `foo/type_.rs`).
//! - Modules and types named after primitive types used by generated code (such as `i32` or `str`) get a trailing
//!   underscore.
//! - Fields named like a method every builder has (`new`, `finish`, `finish_length_delimited`, `from_writer`,
//!   `into_writer`, and `reset`) get a trailing underscore, as for the method `new_` for a field `new`.
//! - Characters that can't appear in identifiers are replaced with `_`, and names starting with a digit get a leading
//!   `_`.
//! - If the module for the types nested in a message would have the message's own name (as for a message named
//!   `foo`), it gets a trailing underscore (`foo_`).
//!
//! If two different definitions still end up with the same Rust name (for example, the fields `fooBar` and `foo_bar`,
//! or a message `Foo` with nested types and a package `….foo`, which both need a module `foo`), `compile` fails with
//! [`Error::GeneratedNameCollision`], naming both definitions, rather than renaming one of them silently.
//!
//! # Supported Protocol Buffers features
//!
//! - `proto2` and `proto3` syntax, including every scalar type, nested and recursive messages, enums (including
//!   `allow_alias`), repeated fields (packed and unpacked, with `[packed = …]`), maps (with scalar, enum, or message
//!   values), `oneof`s, `optional` and `required` fields, imports (including `import public` and `import weak`),
//!   reserved names and numbers, and options (which are parsed, but only `packed`, `default`, and `allow_alias`
//!   affect the generated code).
//! - `required` fields aren't checked: the generated docs say a field is required, but the message is encoded
//!   whether or not it is set.
//! - Default values (`[default = …]`) are validated, but not written: decoders apply them to missing fields.
//! - Extensions (`extend` blocks and `extensions` ranges) and services are parsed and ignored: no code is generated
//!   for them.
//! - Editions (`edition = "2023";`) and groups are rejected, with [`Error::Unsupported`].
//!
//! Besides syntax errors, `compile` rejects definitions that `protoc` would reject, such as duplicate or reserved field
//! numbers and names, field numbers out of range, unresolvable types, and invalid map key types.
//!
//! # Versioning
//!
//! Generated code depends on internals of `piecemeal` that aren't part of its public API, so the two crates are
//! released together, with the same version: **always use the same version of `piecemeal` and `piecemeal-build`**.
//! `piecemeal-build` depends on the exact matching version of `piecemeal`, so Cargo won't resolve mismatched versions
//! of the two, and generated code checks the version of `piecemeal` it's compiled against, failing to compile with an
//! error that explains which versions to use otherwise.
//!
//! The minimum supported Rust version (MSRV) is **1.88**, for both the code generator and the code it generates.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod comments;
mod config;
pub use self::config::ConfigBuilder;

pub mod errors;
pub use self::errors::Error;
mod keywords;
mod parser;
mod types;

// Also built for tests, so that the fuzzing entry points are covered by the unit tests.
#[cfg(any(test, feature = "__fuzz"))]
#[doc(hidden)]
pub mod __fuzz;

/// Returns the conformance tests' `.proto` files directory, which some unit tests read, or `None` (after printing a
/// note) if it doesn't exist, as when testing the published crate rather than the workspace.
#[cfg(test)]
fn conformance_protos_dir() -> Option<std::path::PathBuf> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../piecemeal-conformance/protos");
    if dir.is_dir() {
        Some(dir)
    } else {
        eprintln!("skipping: {} doesn't exist", dir.display());
        None
    }
}
