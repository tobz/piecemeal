//! Build Protocol Buffers messages incrementally, one field at a time, without first materializing the whole message
//! as Rust structs.
//!
//! `piecemeal` is the runtime half of a pair of crates: [`piecemeal-build`](https://docs.rs/piecemeal-build) reads
//! `.proto` files from your `build.rs` and generates a *builder* type for each message, and this crate provides what
//! those builders need at run time. Each generated builder has one method per field, which encodes the field
//! immediately, so values can come straight from your own data structures, iterators, or borrowed data.
//!
//! # What it is, and isn't
//!
//! - **Encode-only.** `piecemeal` serializes messages. It does not deserialize them: use a general-purpose Protocol
//!   Buffers library, such as [`prost`](https://docs.rs/prost), to decode.
//! - **No intermediate structs.** There is no `struct Person { name: String, .. }` to fill in first, so there are no
//!   per-field allocations, no cloning to satisfy owned field types, and no `Vec`s of nested messages. Nested messages,
//!   repeated fields, and maps are written through closures, in whatever order and quantity your data produces them.
//! - **Buffered at the top level.** Protocol Buffers prefixes every embedded message with its length, which isn't
//!   known until the message is complete. So builders write encoded fields into a [`ScratchWriter`], which records where
//!   each embedded message starts and ends, and `finish` copies the finished top-level message to your output, with the
//!   lengths inserted. The encoded bytes of the top-level message being built are held in memory (and copied twice:
//!   once into the scratch buffer, once to the output), but nothing else is. Reuse one `ScratchWriter` for many
//!   messages, so its buffer is only allocated once.
//! - **Standard wire format.** The output is ordinary Protocol Buffers, readable by any decoder. Fields are written in
//!   the order their builder methods are called, and a field is only written if its method is called (even with a
//!   default value, such as `0` or `""`).
//!
//! # Quick start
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
//! Write a `.proto` file, such as `protos/tutorial.proto`:
//!
//! ```proto
//! syntax = "proto3";
//! package tutorial;
//!
//! message Person {
//!     string name = 1;
//!     int32 age = 2;
//!     string email = 3;
//! }
//!
//! message Greeting {
//!     string message = 1;
//!     Person sender = 2;
//! }
//! ```
//!
//! Generate code for it from `build.rs`. `piecemeal-build` parses `.proto` files itself, so `protoc` isn't needed; see
//! its [documentation](https://docs.rs/piecemeal-build) for every option, the layout of the generated code, and how
//! `.proto` names become Rust names.
//!
//! ```ignore
//! // build.rs
//! fn main() -> Result<(), piecemeal_build::Error> {
//!     piecemeal_build::ConfigBuilder::new()
//!         .input_files(&["protos/tutorial.proto"])
//!         .include_paths(&["protos"])
//!         .compile()
//! }
//! ```
//!
//! The code is written to Cargo's `OUT_DIR`, and Cargo reruns the build script whenever one of the `.proto` files
//! changes. Include it in your crate: the generated `mod.rs` declares a module for each `.proto` package (here,
//! `tutorial`).
//!
//! ```ignore
//! // src/lib.rs (or src/main.rs)
//! pub mod protos {
//!     include!(concat!(env!("OUT_DIR"), "/mod.rs"));
//! }
//! ```
//!
//! Each message `Person` gets a builder, `PersonBuilder`. A top-level builder is created from a [`ScratchWriter`], and
//! `finish` writes the encoded message to any [`std::io::Write`] implementation, such as a `Vec<u8>`:
//!
//! ```
//! # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::tutorial; }
//! # #[cfg(feature = "__docs")]
//! # fn main() -> std::io::Result<()> {
//! use piecemeal::ScratchWriter;
//! use protos::tutorial::{GreetingBuilder, PersonBuilder};
//!
//! // Create one scratch writer, and reuse it for every message.
//! let mut scratch = ScratchWriter::new(Vec::new());
//!
//! // Scalar fields take their values directly. Strings and bytes can be borrowed.
//! let mut person = PersonBuilder::new(&mut scratch);
//! person.name("Alice")?.age(30)?;
//!
//! let mut output = Vec::new();
//! person.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x05Alice\x10\x1e");
//!
//! // Embedded messages are written by a closure, which is given the embedded message's builder.
//! let mut greeting = GreetingBuilder::new(&mut scratch);
//! greeting
//!     .message("Hi")?
//!     .sender(|sender| {
//!         sender.name("Alice")?.age(30)?;
//!         Ok(())
//!     })?;
//!
//! output.clear();
//! greeting.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x02Hi\x12\x09\x0a\x05Alice\x10\x1e");
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "__docs"))] fn main() {}
//! ```
//!
//! To write many messages to a file or socket, wrap it in a [`BufWriter`](std::io::BufWriter) (`finish` writes each
//! message in several small pieces), and use `finish_length_delimited`, which prefixes each message with its length so
//! that a reader can tell where one ends and the next begins:
//!
//! ```
//! # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::tutorial; }
//! # #[cfg(feature = "__docs")]
//! # fn main() -> std::io::Result<()> {
//! use std::io::{self, BufWriter, Write as _};
//!
//! use piecemeal::ScratchWriter;
//! use protos::tutorial::PersonBuilder;
//!
//! struct User {
//!     name: String,
//!     age: i32,
//! }
//!
//! fn write_users(users: &[User], output: impl io::Write) -> io::Result<()> {
//!     let mut output = BufWriter::new(output);
//!     let mut scratch = ScratchWriter::with_capacity(1024);
//!     for user in users {
//!         let mut person = PersonBuilder::new(&mut scratch);
//!         person.name(&user.name)?.age(user.age)?;
//!         person.finish_length_delimited(&mut output)?;
//!     }
//!     output.flush()
//! }
//!
//! let users = [
//!     User { name: "Alice".into(), age: 30 },
//!     User { name: "Bob".into(), age: 25 },
//! ];
//! // This could be a `File` or `TcpStream` instead.
//! let mut file = Vec::new();
//! write_users(&users, &mut file)?;
//! assert_eq!(file, b"\x09\x0a\x05Alice\x10\x1e\x07\x0a\x03Bob\x10\x19");
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "__docs"))] fn main() {}
//! ```
//!
//! Repeated fields, maps, enums, and oneofs work the same way:
//!
//! ```
//! # #[cfg(feature = "__docs")]
//! # fn main() -> std::io::Result<()> {
//! # use piecemeal::{ScratchWriter, docs::blog::{PostBuilder, PostStatus}};
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut post = PostBuilder::new(&mut scratch);
//! post.tags(|tags| tags.add_many(["rust", "protobuf"]))?            // repeated string
//!     .metadata(|entries| entries.write_entry("lang", "en"))?       // map<string, string>
//!     .status(PostStatus::PUBLISHED)?                               // enum
//!     .featured_media(|media| media.image_url("cover.jpg"))?;       // oneof
//! # let mut output = Vec::new();
//! # post.finish(&mut output)?;
//! # assert_eq!(output, b"\x22\x04rust\x22\x08protobuf\x32\x0a\x0a\x04lang\x12\x02en\x38\x01\x42\x09cover.jpg");
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "__docs"))] fn main() {}
//! ```
//!
//! # Guide
//!
//! The [`docs`] module is a guided tour of everything generated builders can do, with runnable examples:
//! [getting started][docs-getting-started], [scalar fields][docs-scalar-fields], [nested
//! messages][docs-nested-messages], [repeated fields][docs-repeated-fields], [maps][docs-maps], [enums][docs-enums],
//! [oneofs][docs-oneofs], and [streaming][docs-streaming], followed by a [reference][docs-generated-code] for the
//! generated code. The [`examples`
//! crate](https://github.com/tobz/piecemeal/tree/main/examples) in the repository is a complete project using both
//! crates.
//!
//! The runtime types that appear in generated code are:
//!
//! - [`ScratchWriter`] and [`ScratchBuffer`]: the buffer a message is encoded into before it is finished.
//! - [`RepeatedBuilder`], [`GenericMapBuilder`], and [`MessageMapBuilder`]: given to the closures that write repeated
//!   and map fields.
//! - [`Writer`]: the bound on the outputs that finished messages can be written to (any [`std::io::Write`]).
//! - [`Enumeration`] and [`UnknownEnumValue`]: implemented and used by generated enums.
//! - The [marker types](types::protobuf), such as [`Varint<i64>`](types::protobuf::Varint) and
//!   [`Str`](types::protobuf::Str), which name the Protocol Buffers type of a repeated or map field, and determine which
//!   Rust values it accepts.
//!
//! # Supported Protocol Buffers features
//!
//! | Feature                                                  | Support                                               |
//! |----------------------------------------------------------|-------------------------------------------------------|
//! | `proto2` and `proto3` syntax                             | Supported                                             |
//! | Every scalar type (`int32` … `bytes`)                    | Supported                                             |
//! | Nested, imported, and recursive messages                 | Supported                                             |
//! | Enums (open and closed, `allow_alias`)                   | Supported                                             |
//! | Repeated fields, packed and unpacked (`[packed = …]`)    | Supported; packed by default in `proto3`              |
//! | Maps with scalar, enum, or message values                | Supported                                             |
//! | `oneof`                                                  | Supported                                             |
//! | `optional` (`proto2` and `proto3`) and `required`        | Supported; `required` fields aren't checked           |
//! | `[default = …]`                                          | Validated; applied by decoders when a field is unset  |
//! | Extensions (`extend`)                                    | Parsed and ignored                                    |
//! | Services                                                 | Parsed and ignored                                    |
//! | Editions (`edition = "2023"`) and groups                 | Rejected with an error by `piecemeal-build`           |
//! | Deserialization                                          | Not supported                                         |
//!
//! # Versioning
//!
//! Generated code relies on internals of this crate that aren't part of its public API, so `piecemeal` and
//! `piecemeal-build` are released together, with the same version: **always use the same version of both**, and
//! upgrade them together. `piecemeal-build` depends on the exact matching version of `piecemeal`, so Cargo refuses to
//! mix versions, and generated code checks the version of `piecemeal` it is compiled against, failing to compile (with
//! an error saying which versions to use) if it was generated by an incompatible version of `piecemeal-build`.
//!
//! As usual for `0.x` crates, a minor release (`0.1` to `0.2`) may contain breaking changes, while a patch release
//! (`0.1.0` to `0.1.1`) won't.
//!
//! # Minimum supported Rust version
//!
//! The minimum supported Rust version (MSRV) of both crates is **1.88**. Raising it is not considered a breaking change,
//! but only happens in a minor release.
//!
#![cfg_attr(any(docsrs, feature = "__docs"), doc = "[`docs`]: crate::docs")]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[`docs`]: https://docs.rs/piecemeal/latest/piecemeal/docs/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-getting-started]: crate::docs::getting_started"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-getting-started]: https://docs.rs/piecemeal/latest/piecemeal/docs/getting_started/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-scalar-fields]: crate::docs::scalar_fields"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-scalar-fields]: https://docs.rs/piecemeal/latest/piecemeal/docs/scalar_fields/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-nested-messages]: crate::docs::nested_messages"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-nested-messages]: https://docs.rs/piecemeal/latest/piecemeal/docs/nested_messages/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-repeated-fields]: crate::docs::repeated_fields"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-repeated-fields]: https://docs.rs/piecemeal/latest/piecemeal/docs/repeated_fields/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-maps]: crate::docs::maps"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-maps]: https://docs.rs/piecemeal/latest/piecemeal/docs/maps/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-enums]: crate::docs::enums"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-enums]: https://docs.rs/piecemeal/latest/piecemeal/docs/enums/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-oneofs]: crate::docs::oneofs"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-oneofs]: https://docs.rs/piecemeal/latest/piecemeal/docs/oneofs/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-streaming]: crate::docs::streaming"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-streaming]: https://docs.rs/piecemeal/latest/piecemeal/docs/streaming/index.html"
)]
#![cfg_attr(
    any(docsrs, feature = "__docs"),
    doc = "[docs-generated-code]: crate::docs::generated_code"
)]
#![cfg_attr(
    not(any(docsrs, feature = "__docs")),
    doc = "[docs-generated-code]: https://docs.rs/piecemeal/latest/piecemeal/docs/generated_code/index.html"
)]
#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

#[cfg(any(docsrs, feature = "__docs"))]
pub mod docs;

pub mod builder;
mod encoding;
pub(crate) mod helpers;
pub mod io;
pub mod types;

#[doc(hidden)]
#[path = "private.rs"]
pub mod __private;

pub use self::builder::{GenericMapBuilder, MessageMapBuilder, RepeatedBuilder};
pub use self::io::{
    scratch::{ScratchBuffer, ScratchWriter},
    writer::Writer,
};
pub use self::types::{Enumeration, UnknownEnumValue};
