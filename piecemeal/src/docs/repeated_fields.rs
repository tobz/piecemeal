//! Repeated fields and packed encoding.
//!
//! Piecemeal supports repeated fields for both scalar and message types, with automatic
//! packed encoding for scalar types in proto3.
//!
//! # Proto Definition
//!
//! ```proto
//! message Post {
//!     repeated string tags = 4;
//!     repeated Comment comments = 5;
//!     repeated int64 edit_timestamps = 16;
//!     repeated int32 scores = 18 [packed = false];
//! }
//! ```
//!
//! # Repeated Scalar Fields
//!
//! Repeated scalar fields have a method named after the field, which takes a closure that receives a
//! [`RepeatedBuilder`]. Call [`add`](crate::RepeatedBuilder::add) once per value:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.tags(|tags| {
//!     tags.add("rust")?;
//!     tags.add("protobuf")?;
//!     tags.add("serialization")?;
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // `string` fields can't be packed: each element is its own field, with its own tag.
//! assert_eq!(output, b"\x22\x04rust\x22\x08protobuf\x22\x0dserialization");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! ## Adding Multiple Values at Once
//!
//! Use `add_many()` to add multiple values from any `IntoIterator`. Values can be owned or borrowed, so you can pass a
//! collection by reference (or iterate over it) without cloning or converting its items:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let my_tags = vec!["rust", "protobuf", "serialization"];
//! let more_tags: Vec<String> = vec!["incremental".to_string()];
//!
//! builder.tags(|tags| {
//!     tags.add_many(&my_tags)?;          // yields `&&str`
//!     tags.add_many(more_tags.iter())?;  // yields `&String`
//!     tags.add(&more_tags[0])?;          // a single `&String`
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! You can also use array literals directly:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.tags(|tags| tags.add_many(["rust", "protobuf"]))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! ## Accepted Value Types
//!
//! [`add`](crate::RepeatedBuilder::add) and [`add_many`](crate::RepeatedBuilder::add_many) accept the same values as the field's
//! [marker type](crate::types::protobuf): `string` fields accept anything implementing `AsRef<str>`, `bytes` fields
//! anything implementing `AsRef<[u8]>`, and numeric fields their Rust type, references to it, and narrower types that
//! convert losslessly. For example, a `repeated int64` field accepts a `&Vec<u32>` directly, but a `repeated uint64`
//! field won't accept signed integers, as negative values can't be represented. 64-bit fields also accept `usize` (or,
//! for signed fields, `isize`), so lengths and indices can be written without casts. Enum fields accept the enum, a
//! reference to it, or a raw `i32`.
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // `edit_timestamps` is a `repeated int64`, so it accepts `u32`s (by value or by reference), and other integers
//! // that convert to `i64` losslessly.
//! let seconds: Vec<u32> = vec![1, 2];
//! let offset: i16 = 2;
//! builder.edit_timestamps(|timestamps| {
//!     timestamps.add_many(&seconds)?;
//!     timestamps.add(offset)
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x82, 0x01, 0x03, 1, 2, 2]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Since these methods are generic, integer literals don't always infer a type on their own; add a suffix (e.g.
//! `5u64`) if the compiler asks for one.
//!
//! ## Errors and Rollback
//!
//! If the closure returns an error, every element it added is discarded, and the field method returns the error; the
//! rest of the message is unaffected. This lets you abandon a field part way through, for example when a fallible
//! iterator fails:
//!
//! ```
//! use std::io;
//!
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let rows: Vec<Result<i64, &str>> = vec![Ok(1), Ok(2), Err("corrupt row")];
//! let result = builder.edit_timestamps(|timestamps| {
//!     for row in &rows {
//!         timestamps.add(row.map_err(io::Error::other)?)?;
//!     }
//!     Ok(())
//! });
//! assert!(result.is_err());
//!
//! // Neither `1` nor `2` was written.
//! builder.title("Hi")?;
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x02Hi");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Repeated Message Fields
//!
//! Repeated message fields use `add_<field>` with a closure for each message:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder
//!     .title("My Post")?
//!     .add_comments(|comment| {
//!         comment
//!             .author_name("Alice")?
//!             .content("Great post!")?
//!             .timestamp(1704067200)?;
//!         Ok(())
//!     })?
//!     .add_comments(|comment| {
//!         comment
//!             .author_name("Bob")?
//!             .content("Thanks for sharing.")?
//!             .timestamp(1704070800)?;
//!         Ok(())
//!     })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Each call to `add_comments()` adds one message to the repeated field (even if the closure sets no fields, which
//! adds an empty message). Call it multiple times to add multiple messages. Messages can't be packed, so each one is
//! written as its own field, just as if it were a singular message field written several times. If the closure
//! returns an error, only the message it was building is discarded.
//!
//! # Adding Messages from a Collection
//!
//! To add messages from a collection, iterate and call the add method for each:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! struct CommentData {
//!     author: &'static str,
//!     text: &'static str,
//!     time: i64,
//! }
//!
//! let comments = vec![
//!     CommentData { author: "Alice", text: "Great!", time: 1000 },
//!     CommentData { author: "Bob", text: "Thanks!", time: 2000 },
//! ];
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.title("My Post")?;
//!
//! for c in &comments {
//!     builder.add_comments(|comment| {
//!         comment
//!             .author_name(c.author)?
//!             .content(c.text)?
//!             .timestamp(c.time)?;
//!         Ok(())
//!     })?;
//! }
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Packed Encoding
//!
//! In proto3, repeated scalar numeric fields (that is, everything except `string`, `bytes`, and messages; enums
//! included) use packed encoding by default, and can opt out with `[packed = false]`; in proto2, fields opt in with
//! `[packed = true]`. Packed encoding is more compact on the wire:
//! the field tag and a length are written once, followed by all of the values back to back.
//!
//! Piecemeal handles packed encoding automatically. For a packed field, each call to the field method writes a single
//! packed record containing every value added in its closure, whether by `add()`, `add_many()`, or
//! `add_many_mapped()`, in any combination. This is the canonical encoding, and matches what other Protocol Buffers
//! implementations produce:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.edit_timestamps(|timestamps| {
//!     timestamps.add(1)?;
//!     timestamps.add_many([2, 3])?;
//!     timestamps.add(4)
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // One tag (field 16, length-delimited), one length (4 bytes), then the four values.
//! assert_eq!(output, [0x82, 0x01, 0x04, 1, 2, 3, 4]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! If the closure adds no values, nothing at all is written for the field, rather than an empty packed record:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let no_edits: Vec<i64> = Vec::new();
//! builder.edit_timestamps(|timestamps| timestamps.add_many(&no_edits))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert!(output.is_empty());
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Calling the field method more than once writes one packed record per call. That's still valid -- decoders
//! concatenate them -- but adding all of the values in a single call produces smaller, canonical output.
//!
//! For unpacked fields (and for `string` and `bytes` fields, which can't be packed), every value is written as its own
//! tagged field, however it was added. In `blog.proto`, `scores` is declared `[packed = false]`:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.scores(|scores| scores.add_many([1, 2, 3]))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // The tag of field 18 (as a varint) before each value.
//! assert_eq!(output, [0x90, 0x01, 1, 0x90, 0x01, 2, 0x90, 0x01, 3]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! In proto2 files, repeated fields are unpacked unless declared `[packed = true]`; the [`legacy`](super::legacy)
//! module has one of each:
//!
//! ```proto
//! syntax = "proto2";
//!
//! message Account {
//!     repeated int32 scores = 4;
//!     repeated int32 packed_scores = 5 [packed = true];
//! }
//! ```
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::legacy::AccountBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = AccountBuilder::new(&mut scratch);
//!
//! builder
//!     .scores(|scores| scores.add_many([1, 2]))?
//!     .packed_scores(|scores| scores.add_many([1, 2]))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x20, 1, 0x20, 2, 0x2a, 0x02, 1, 2]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Decoders accept both encodings for any repeated numeric field, so changing a field's packing doesn't break
//! compatibility.
//!
//! [`RepeatedBuilder`]: crate::RepeatedBuilder
