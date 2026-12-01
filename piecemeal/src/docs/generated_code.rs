//! Reference: the generated code.
//!
//! This page describes what `piecemeal-build` generates for each `.proto` definition: the module layout, the types
//! and methods generated for messages, fields, enums, and oneofs, which Rust values each field type accepts, and how
//! `.proto` names become Rust names. The [`piecemeal-build`
//! documentation](https://docs.rs/piecemeal-build/latest/piecemeal_build/) covers generating the code.
//!
//! # Module Layout
//!
//! Code is generated for each `.proto` package (all the input files with the same package share a module), and for
//! each input file without a package (in a module named after the file). The output directory holds a `mod.rs`
//! declaring the top-level modules, which you `include!` in your crate; each package becomes a module nested
//! according to its dotted name, in a file of its own. For example, for the input files
//!
//! - `metrics.proto`, with `package metrics.v1;`
//! - `orders.proto`, with `package shop.orders;`
//! - `cart.proto`, with `package shop;`
//! - `common_types.proto`, with no package
//!
//! the output directory holds:
//!
//! ```text
//! .piecemeal-files    the list of files generated here
//! mod.rs              declares the modules `common_types`, `metrics`, and `shop`
//! common_types.rs     the module `common_types`
//! metrics/mod.rs      the module `metrics` (it has no definitions, so it only declares `v1`)
//! metrics/v1.rs       the module `metrics::v1`
//! shop/mod.rs         the module `shop`, which also declares `orders`
//! shop/orders.rs      the module `shop::orders`
//! ```
//!
//! Within a package's module:
//!
//! - each message `Foo` gets a builder type `FooBuilder`, and a data-less type `Foo` naming the message;
//! - each enum gets a Rust enum;
//! - each oneof `bar` in a message `Foo` gets a builder type `FooBarOneOfBuilder`, next to `FooBuilder`;
//! - the messages and enums nested in a message `Foo` are in a submodule, `foo`.
//!
//! Generated code refers to everything by its full path, so the names of your messages and fields can't clash with
//! anything it uses (a message may be named `Result`, `Bytes`, or `Writer`, for example). Each generated file also
//! starts with a compile-time check that it is used with a compatible version of the `piecemeal` crate: if the two
//! crates' versions don't match, compilation fails at that check, with a comment explaining how to fix it.
//!
//! # Messages
//!
//! For each message, such as `message Person { .. }` in [`tutorial`](super::tutorial), the generated code has:
//!
//! | Item                                     | Purpose                                                              |
//! |------------------------------------------|----------------------------------------------------------------------|
//! | `struct PersonBuilder<'w, S>`            | Encodes a `Person`, borrowing a [`ScratchWriter<S>`] for `'w`.       |
//! | `PersonBuilder::new(&mut scratch)`       | Creates a builder for a top-level `Person` (resetting `scratch`).    |
//! | one method per field (see below)         | Encodes the field, immediately.                                      |
//! | `finish(self, &mut output)`              | Writes the message to `output`, and resets the scratch writer.       |
//! | `finish_length_delimited(self, &mut output)` | Same, but prefixes the message with its length, as a varint.     |
//! | `struct Person`                          | A data-less type naming the message, used as the value type of maps. |
//!
//! Builders for embedded messages are never created directly: they're passed to the closures given to the methods of
//! the parent builder, by `&mut` (so `finish`, which takes the builder by value, can't be called on them). `S` is the scratch writer's
//! [`ScratchBuffer`] type, which is usually `Vec<u8>`; code that writes messages can be generic over it, as in `fn
//! write<S: ScratchBuffer>(person: &mut PersonBuilder<'_, S>) -> io::Result<()>`.
//!
//! Builders implement `Debug`, and are `#[must_use]`; they hold nothing but the borrowed scratch writer. The `Person`
//! type derives `Debug`, `Clone`,
//! `Copy`, `Default`, `PartialEq`, `Eq`, and `Hash`.
//!
//! # Field Methods
//!
//! Each field gets one method on its message's builder, named after the field. Every field method returns
//! `io::Result<&mut Self>`, so calls can be chained with `?`. Methods taking a closure require it to return
//! `io::Result<()>`; if it returns an error, everything it wrote is rolled back, and the method returns the error.
//!
//! | Field                                     | Method                                                                 |
//! |-------------------------------------------|------------------------------------------------------------------------|
//! | `int32 age = 2;`                          | `age(value: i32)`                                                      |
//! | `string name = 1;`                        | `name(value: impl AsRef<str>)`                                         |
//! | `bytes thumbnail = 13;`                   | `thumbnail(value: impl AsRef<[u8]>)`                                   |
//! | `PostStatus status = 7;`                  | `status(value)`, taking a `PostStatus`, `&PostStatus`, or `i32`        |
//! | `Author author = 3;`                      | `author(\|b: &mut AuthorBuilder<'_, S>\| ..)`                          |
//! | `repeated int64 edit_timestamps = 16;`    | `edit_timestamps(\|r: &mut RepeatedBuilder<'_, S, Varint<i64>>\| ..)`  |
//! | `repeated Comment comments = 5;`          | `add_comments(\|b: &mut CommentBuilder<'_, S>\| ..)`, once per message |
//! | `map<string, string> metadata = 6;`       | `metadata(\|m: &mut GenericMapBuilder<'_, S, Str, Str>\| ..)`          |
//! | `map<string, Author> contributors = 15;`  | `contributors(\|m: &mut MessageMapBuilder<'_, S, Str, Author>\| ..)`   |
//! | `oneof featured_media { .. }`             | `featured_media(\|o: PostFeaturedMediaOneOfBuilder<'_, S>\| ..)`       |
//!
//! `optional` and `required` fields (in proto2, or `optional` in proto3) get the same methods as other singular
//! fields: presence is expressed by calling the method or not, and `required` fields aren't checked (see
//! [scalar fields](super::scalar_fields#required-fields-proto2)).
//!
//! Calling a method writes its field every time: a singular field set twice is written twice (decoders keep the last
//! value, or merge message values), and the elements or entries added by each call to a repeated or map field's
//! method are written after those of earlier calls. A packed repeated field gets one packed record per call (and none
//! for a call that adds nothing).
//!
//! The [`RepeatedBuilder`], [`GenericMapBuilder`], and [`MessageMapBuilder`] passed to the closures are documented
//! with the runtime crate. For repeated message fields, the method is `add_<field>`, called once per element, as
//! there's nothing else to add elements with.
//!
//! # Field Types
//!
//! Singular numeric fields take exactly their Rust type, so that literals always infer the right type. The builders
//! of repeated and map fields are named with [marker types](crate::types::protobuf), which also accept references,
//! and narrower types that convert losslessly:
//!
//! | `.proto` type | Singular method takes   | Marker                    | Repeated and map fields also accept                 |
//! |---------------|-------------------------|---------------------------|-----------------------------------------------------|
//! | `double`      | `f64`                   | [`Double`]                | `f32`, `i8`, `i16`, `i32`, `u8`, `u16`, `u32`       |
//! | `float`       | `f32`                   | [`Float`]                 | `i8`, `i16`, `u8`, `u16`                            |
//! | `int32`       | `i32`                   | [`Varint<i32>`][Varint]   | `i8`, `i16`, `u8`, `u16`                            |
//! | `int64`       | `i64`                   | [`Varint<i64>`][Varint]   | `i8`, `i16`, `i32`, `isize`, `u8`, `u16`, `u32`     |
//! | `uint32`      | `u32`                   | [`Varint<u32>`][Varint]   | `u8`, `u16`                                         |
//! | `uint64`      | `u64`                   | [`Varint<u64>`][Varint]   | `u8`, `u16`, `u32`, `usize`                         |
//! | `sint32`      | `i32`                   | [`Sint32<i32>`][Sint32]   | `i8`, `i16`, `u8`, `u16`                            |
//! | `sint64`      | `i64`                   | [`Sint64<i64>`][Sint64]   | `i8`, `i16`, `i32`, `isize`, `u8`, `u16`, `u32`     |
//! | `fixed32`     | `u32`                   | [`Fixed32<u32>`][Fixed32] | `u8`, `u16`                                         |
//! | `fixed64`     | `u64`                   | [`Fixed64<u64>`][Fixed64] | `u8`, `u16`, `u32`, `usize`                         |
//! | `sfixed32`    | `i32`                   | [`Sfixed32<i32>`][Sfixed32] | `i8`, `i16`, `u8`, `u16`                          |
//! | `sfixed64`    | `i64`                   | [`Sfixed64<i64>`][Sfixed64] | `i8`, `i16`, `i32`, `isize`, `u8`, `u16`, `u32`   |
//! | `bool`        | `bool`                  | [`Varint<bool>`][Varint]  |                                                     |
//! | `string`      | any `impl AsRef<str>`   | [`Str`]                   |                                                     |
//! | `bytes`       | any `impl AsRef<[u8]>`  | [`Bytes`]                 |                                                     |
//! | enum `E`      | `E`, `&E`, or `i32`     | [`Enum<E>`][Enum]         |                                                     |
//! | message `M`   | a closure               | `M` (the data-less type)  |                                                     |
//!
//! `string` fields accept `&str`, `String`, `&String`, `Cow<str>`, `Box<str>`, `Arc<str>`, and so on, but not byte
//! slices (as they must be valid UTF-8). `bytes` fields accept `&[u8]`, `Vec<u8>`, `&Vec<u8>`, `[u8; N]`, `&[u8; N]`,
//! `Cow<[u8]>`, and so on, and also strings. Enum fields accept a raw `i32`, for values without a variant in the
//! generated enum.
//!
//! For example, a function writing any `repeated int64` field names its builder with the `Varint<i64>` marker:
//!
//! ```
//! use std::io;
//!
//! use piecemeal::types::protobuf::Varint;
//! use piecemeal::{RepeatedBuilder, ScratchBuffer, ScratchWriter};
//! use piecemeal::docs::blog::PostBuilder;
//!
//! fn add_lengths<S: ScratchBuffer>(
//!     field: &mut RepeatedBuilder<'_, S, Varint<i64>>,
//!     words: &[&str],
//! ) -> io::Result<()> {
//!     // `str::len` returns a `usize`, which `int64` doesn't accept (it could be too large), so convert it.
//!     field.add_many_mapped(words, |word| i64::try_from(word.len()).unwrap_or(i64::MAX))
//! }
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.edit_timestamps(|field| add_lengths(field, &["a", "bc"]))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x82, 0x01, 0x02, 1, 2]);
//! # Ok::<(), io::Error>(())
//! ```
//!
//! # Enums
//!
//! For each enum, such as `PostStatus` in [`blog`](super::blog), the generated code has:
//!
//! - a `#[repr(i32)]` Rust enum with one variant per value (named exactly as in the `.proto` file), and its number as
//!   the discriminant, deriving `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, and `Hash`;
//! - an associated constant for each alias (with `allow_alias`), equal to the first variant with its number;
//! - implementations of [`Enumeration`](crate::Enumeration), `Default` (the first value), `TryFrom<i32>` (failing
//!   with [`UnknownEnumValue`](crate::UnknownEnumValue)), and `From<PostStatus> for i32`;
//! - the methods `as_str_name` and `from_str_name`, converting to and from the names in the `.proto` file.
//!
//! See [enums](super::enums) for examples.
//!
//! # Oneofs
//!
//! For each oneof, such as `featured_media` in `Post`, the message's builder has a method named after the oneof,
//! taking a closure that is given (by value) a `PostFeaturedMediaOneOfBuilder`. That builder has one method per
//! member, named after the member, taking the same arguments as the method for an ordinary field of the same type,
//! but consuming the oneof builder and returning `io::Result<()>`, so that at most one member can be written. See
//! [oneofs](super::oneofs) for examples.
//!
//! # Naming
//!
//! Names from `.proto` files are turned into Rust identifiers as follows:
//!
//! - **Modules**: each package segment becomes a `snake_case` module, so the package `com.MyCompany.api` is the module
//!   `com::my_company::api` (written to `com/my_company/api.rs`). Files without a package get a module named after
//!   the file (`MyProtos.proto` is `my_protos`).
//! - **Types**: messages and enums keep their `.proto` names. A message `Person` gets a `PersonBuilder`, and its
//!   nested types live in the submodule `person`. If a message's name is already `snake_case` (e.g. `person`), its
//!   submodule gets a trailing underscore (`person_`), so that it doesn't collide with the message's own type. Oneof
//!   builders are named after the message and the oneof, in `CamelCase` (`PostFeaturedMediaOneOfBuilder`).
//! - **Enum variants** keep their `.proto` names verbatim, including any prefix (see
//!   [enums](super::enums#variant-names)).
//! - **Builder methods**: field and oneof names are converted to `snake_case` (`firstName` is `.first_name(...)`), and
//!   repeated message fields get an `add_` prefix (`add_comments`).
//! - **Rust keywords** become raw identifiers (a field named `type` is `.r#type(...)`), except where Rust doesn't
//!   allow raw identifiers: `self`, `Self`, `super`, and `crate` get a trailing underscore instead (`.self_(...)`), as
//!   do keywords in module names (the package `foo.async` is the module `foo::async_`), since module names are also
//!   file names. Messages and enums named like primitive types (e.g. `i32`) get a trailing underscore too.
//! - **Reserved method names**: fields named `new`, `finish`, `finish_length_delimited`, `from_writer`,
//!   `into_writer`, or `reset` get a trailing underscore (`.new_(...)`), so they never collide with the methods every
//!   builder defines (or reserves). Repeated message fields don't need this, as their method is `add_<name>`.
//!
//! If two `.proto` names still map to the same Rust identifier (e.g. fields `fooBar` and `foo_bar`), code generation
//! fails with [`Error::GeneratedNameCollision`](https://docs.rs/piecemeal-build/latest/piecemeal_build/errors/enum.Error.html#variant.GeneratedNameCollision)
//! rather than generating code that doesn't compile.
//!
//! # Documentation and Lints
//!
//! Every generated type and method is documented with the Protocol Buffers definition it comes from (e.g. "Writes the
//! field `age` (number 2, `int32`)"). Comments in the `.proto` file immediately before a message, field, oneof, enum,
//! or enum value are included in its docs too, verbatim, in a plain-text block (so that they can't be mistaken for
//! Markdown or doctests).
//!
//! The generated code implements `Debug` for every type, so it compiles cleanly in crates with strict lints (even
//! `#![forbid(missing_docs)]`): it only allows the lints that it would otherwise trigger, such as
//! `non_camel_case_types` and `non_snake_case` for names taken from the `.proto` files, and Clippy's lint groups.
//!
//! # What Isn't Generated
//!
//! - **Decoding.** Generated code only encodes messages; use another Protocol Buffers library to decode them.
//! - **Services** and **extensions** (`extend` blocks, and `extensions` ranges) are parsed and ignored.
//! - **Groups** and **editions** (`edition = "2023";`) aren't supported: `piecemeal-build` reports an error.
//!
//! [`ScratchWriter<S>`]: crate::ScratchWriter
//! [`ScratchBuffer`]: crate::ScratchBuffer
//! [`RepeatedBuilder`]: crate::RepeatedBuilder
//! [`GenericMapBuilder`]: crate::GenericMapBuilder
//! [`MessageMapBuilder`]: crate::MessageMapBuilder
//! [`Double`]: crate::types::protobuf::Double
//! [`Float`]: crate::types::protobuf::Float
//! [Varint]: crate::types::protobuf::Varint
//! [Sint32]: crate::types::protobuf::Sint32
//! [Sint64]: crate::types::protobuf::Sint64
//! [Fixed32]: crate::types::protobuf::Fixed32
//! [Fixed64]: crate::types::protobuf::Fixed64
//! [Sfixed32]: crate::types::protobuf::Sfixed32
//! [Sfixed64]: crate::types::protobuf::Sfixed64
//! [`Str`]: crate::types::protobuf::Str
//! [`Bytes`]: crate::types::protobuf::Bytes
//! [Enum]: crate::types::protobuf::Enum
