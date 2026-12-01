//! Scalar fields and type mappings.
//!
//! Piecemeal supports all Protocol Buffers scalar types, mapping them to appropriate
//! Rust types in the generated builder methods.
//!
//! # Supported Scalar Types
//!
//! | Proto Type   | Rust Type              | Wire Format |
//! |--------------|------------------------|-------------|
//! | `int32`      | `i32`                  | Varint |
//! | `int64`      | `i64`                  | Varint |
//! | `uint32`     | `u32`                  | Varint |
//! | `uint64`     | `u64`                  | Varint |
//! | `sint32`     | `i32`                  | Varint (ZigZag) |
//! | `sint64`     | `i64`                  | Varint (ZigZag) |
//! | `bool`       | `bool`                 | Varint |
//! | `fixed32`    | `u32`                  | Fixed 4 bytes |
//! | `fixed64`    | `u64`                  | Fixed 8 bytes |
//! | `sfixed32`   | `i32`                  | Fixed 4 bytes |
//! | `sfixed64`   | `i64`                  | Fixed 8 bytes |
//! | `float`      | `f32`                  | Fixed 4 bytes |
//! | `double`     | `f64`                  | Fixed 8 bytes |
//! | `string`     | any `impl AsRef<str>`  | Length-delimited |
//! | `bytes`      | any `impl AsRef<[u8]>` | Length-delimited |
//!
//! (The [generated code reference](super::generated_code#field-types) also lists the types accepted by repeated and
//! map fields of each type.)
//!
//! # Using Scalar Fields
//!
//! Each singular scalar field generates a method that takes the appropriate Rust type. Numeric and boolean fields take
//! exactly the Rust type listed above, so that literals like `30` or `4.5` always infer the right type. String and bytes
//! fields are generic, and accept anything that can be borrowed as a `str` or a `[u8]` respectively:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//!
//! // int32 field takes i32
//! builder.age(30)?;
//!
//! // string field takes anything that implements AsRef<str>
//! builder.name("Alice")?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Numeric setters taking their exact type is a deliberate, stable part of the generated API, and differs from repeated
//! and map fields, whose builders also accept references and any losslessly-convertible type (see
//! [`types::protobuf`](crate::types::protobuf)). Singular setters can't do the same without breaking literals: a setter
//! generic over every integer type a `uint64` field accepts would leave an unsuffixed literal like `42` ambiguous, and
//! Rust would fall back to `i32`, which an unsigned field can't accept losslessly. So for singular fields, dereference
//! references (`*x`) and widen narrower values with `.into()`. (Enum setters, which have no literals to worry about, are
//! generic; see [enums](super::enums#using-enums).)
//!
//! # Integer Fields
//!
//! Integer fields use the standard Rust integer types. Use `.into()` for lossless conversions from narrower types, or
//! `as` (or `try_into()`) when the conversion may lose information:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // int64 field takes i64
//! builder.view_count(1000)?;
//!
//! // Narrower integers convert losslessly with .into()
//! let count: u32 = 500;
//! builder.view_count(count.into())?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Floating-Point Fields
//!
//! Floating-point fields use `f32` for `float` and `f64` for `double`. They are encoded as fixed-width IEEE 754 values
//! (four and eight bytes respectively), not as integers:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // double field takes f64
//! builder.rating(4.5)?;
//!
//! // float field takes f32
//! builder.score(9.5)?;
//!
//! // Convert from f32 if needed
//! let rating: f32 = 4.5;
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.rating(rating.into())?;
//!
//! // Integer literals need to be written as floating-point literals
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.rating(5.0)?;
//!
//! // And integer variables converted (losslessly, for integers up to 32 bits wide)
//! let stars: i32 = 4;
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.rating(stars.into())?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # String and Bytes Fields
//!
//! String fields accept any value implementing [`AsRef<str>`]: string literals, `&str`, `String`, `&String`,
//! `Cow<str>`, `Box<str>`, `Arc<str>`, and so on. The value is only borrowed while it is written, so you never need to
//! allocate a `String` just to set a field:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//!
//! // String literals work directly
//! builder.name("Alice")?;
//!
//! // So do owned and borrowed strings
//! let name = String::from("Bob");
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name(&name)?;
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name(name)?;
//!
//! // And string slices
//! let full_name = "Charlie Brown";
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name(&full_name[..7])?;  // "Charlie"
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Because `string` fields must contain valid UTF-8, they don't accept raw bytes. This fails to compile:
//!
//! ```compile_fail
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//!
//! let raw: &[u8] = b"Alice";
//! builder.name(raw)?;  // error: `[u8]` doesn't implement `AsRef<str>`
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Convert the bytes with [`std::str::from_utf8`] first, or use a `bytes` field instead.
//!
//! Similarly, `bytes` fields accept any value implementing [`AsRef<[u8]>`][AsRef]: `&[u8]`, `Vec<u8>`, `&Vec<u8>`,
//! byte arrays and byte string literals, `Cow<[u8]>`, `Box<[u8]>`, and so on. Since every string is a valid sequence of
//! bytes, strings are accepted too:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // Byte string literals and arrays
//! builder.thumbnail(b"\x89PNG")?;
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.thumbnail([0x01, 0x02, 0x03])?;
//!
//! // Owned and borrowed vectors and slices
//! let image: Vec<u8> = vec![0xFF, 0xD8, 0xFF];
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.thumbnail(&image)?;
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.thumbnail(&image[..2])?;
//!
//! // And strings, as their UTF-8 bytes
//! # let mut scratch = ScratchWriter::new(Vec::new());
//! # let mut builder = PostBuilder::new(&mut scratch);
//! builder.thumbnail("GIF89a")?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Boolean Fields
//!
//! Boolean fields take Rust `bool` values:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.is_featured(true)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Setting a Field More Than Once
//!
//! Each call to a field method writes the field, immediately: builders don't remember which fields have been set, so
//! calling a method twice writes the field twice. This is valid Protocol Buffers, and decoders keep the *last* value of
//! a scalar field (and merge all the values of a message field, as if their fields had been written as one message):
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name("a")?.name("b")?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//!
//! // Field 1 (`name`) is written twice; decoders read it as "b".
//! assert_eq!(output, [0x0a, 1, b'a', 0x0a, 1, b'b']);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Fields are written in the order their methods are called, which needn't be the order of their field numbers.
//!
//! # Default Values
//!
//! Builders write every field whose method is called, even when the value is the field's default (`0`, `0.0`,
//! `false`, `""`, empty bytes, or the zero enum value). Most `proto3` encoders skip such values for fields without
//! presence, since decoders can't tell a default value that was written from one that wasn't; piecemeal leaves that
//! choice to you. Writing a default costs a few bytes, but is otherwise harmless, and is required for fields with
//! presence (`optional` fields, and oneof members), where it's how "set to the default" is distinguished from "not
//! set":
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//!
//! let age = 0;
//! builder.name("")?.age(age)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // Both fields are written, with their default values.
//! assert_eq!(output, [0x0a, 0x00, 0x10, 0x00]);
//!
//! // To skip default values, don't call the method for them.
//! let mut builder = PersonBuilder::new(&mut scratch);
//! if age != 0 {
//!     builder.age(age)?;
//! }
//! output.clear();
//! builder.finish(&mut output)?;
//! assert!(output.is_empty());
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Similarly, `proto2` default values (`[default = ...]`) only affect decoders, which use them for fields that
//! weren't written: piecemeal never writes a field you didn't set, whatever its default.
//!
//! # Required Fields (proto2)
//!
//! Fields marked `required` in proto2 files get the same methods as `optional` fields, and piecemeal does **not**
//! check that they're set: if you don't call the method for a required field, the encoded message is missing it, and
//! decoders that enforce required fields will reject the message. Since builders write fields as they go, checking
//! would mean tracking every required field of every message being built; set them yourself, as you would any other
//! field. (The docs of the generated method for a required field say that it is required.)
//!
//! For example, `username` is `required` in the `legacy.Account` message, but a message without it can still be
//! built:
//!
//! ```proto
//! syntax = "proto2";
//!
//! message Account {
//!     required string username = 1;
//!     optional int32 age = 2;
//!     optional string locale = 3 [default = "en"];
//! }
//! ```
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::legacy::AccountBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = AccountBuilder::new(&mut scratch);
//! builder.age(30)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // Only `age` is written: neither the required `username`, nor the default `locale`.
//! assert_eq!(output, [0x10, 30]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Generated Docs
//!
//! Every generated type and method is documented with the Protocol Buffers definition it comes from (e.g. "Writes the
//! field `age` (number 2, `int32`)"). Comments in the `.proto` file immediately before a message, field, oneof, enum,
//! or enum value are included in its docs too, verbatim, in a plain-text block (so that they can't be mistaken for
//! Markdown or doctests).
//!
//! # Why Borrowed Types?
//!
//! Piecemeal only ever borrows the values you pass in, because it encodes them immediately: the bytes of a string
//! or bytes field are copied into the scratch writer when its method is called (and from there to the output when
//! the message is finished), and nothing keeps a reference to the value afterwards. This means:
//!
//! - No allocations for string or byte data beyond the scratch buffer itself: pass whatever you already have, owned
//!   or borrowed
//! - You can serialize data from any source without copying it into an intermediate struct
//! - The borrowed data only needs to live until the field method returns
//!
//! Repeated and map fields follow the same rules, and also accept references, so collections can be written without
//! cloning them; see [`repeated_fields`](super::repeated_fields) and [`maps`](super::maps).
