//! Additional documentation and examples.
//!
//! This module contains detailed documentation with runnable examples demonstrating
//! how to use piecemeal to build Protocol Buffers messages incrementally.
//!
//! # Overview
//!
//! Piecemeal generates builder-style APIs from `.proto` files. Each builder method encodes its field immediately, so
//! messages can be written straight from your own data structures, iterators, or borrowed data:
//!
//! - **No intermediate message structs.** There is no `struct Person { name: String, .. }` to fill in first, so no
//!   per-field allocations, no cloning to satisfy owned field types, and no `Vec`s of nested messages.
//! - **Borrowed input.** Pass `&str`, `&String`, `&[u8]`, or `&Vec<T>`: values are only borrowed while they are written.
//! - **One reusable buffer.** The encoded bytes of the top-level message *are* held in memory while it is built: they
//!   are written to a [`ScratchWriter`](crate::ScratchWriter), and copied to your output when the message is finished
//!   (as the lengths of embedded messages are only known once they're complete). Reusing one `ScratchWriter` for every
//!   message means its buffer is allocated once, and then reused; see [`streaming`] for the details.
//!
//! # Quick Example
//!
//! Given this proto definition:
//!
//! ```proto
//! message Person {
//!     string name = 1;
//!     int32 age = 2;
//! }
//! ```
//!
//! You can build messages like this:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PersonBuilder::new(&mut scratch);
//!
//! builder
//!     .name("Alice")?
//!     .age(30)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x05Alice\x10\x1e");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Topics
//!
//! - [`getting_started`] - Basic setup and your first message
//! - [`scalar_fields`] - Working with scalar types and flexible type acceptance
//! - [`nested_messages`] - Building messages within messages
//! - [`repeated_fields`] - Repeated fields and packed encoding
//! - [`maps`] - Map fields with scalar and message values
//! - [`enums`] - Using enum types
//! - [`oneofs`] - Oneof fields and variant selection
//! - [`streaming`] - Memory use, and writing many messages to files and sockets
//! - [`generated_code`] - Reference: how `.proto` types and names map to the generated Rust code
//!
//! # Example Schemas
//!
//! The examples use the code generated from these `.proto` files, which is in the modules [`tutorial`], [`blog`], and
//! [`legacy`] (the modules a crate including the generated `mod.rs` would get, as described in
//! [`getting_started`]).
//!
//! `tutorial.proto`:
//!
#![doc = concat!("```proto\n", include_str!("../../protos/docs/tutorial.proto"), "```")]
//!
//! `blog.proto`:
//!
#![doc = concat!("```proto\n", include_str!("../../protos/docs/blog.proto"), "```")]
//!
//! `legacy.proto` (a `proto2` file):
//!
#![doc = concat!("```proto\n", include_str!("../../protos/docs/legacy.proto"), "```")]

#[doc(hidden)]
#[path = "generated/mod.rs"]
pub mod generated;

pub use generated::blog;
pub use generated::legacy;
pub use generated::tutorial;

pub mod enums;
pub mod generated_code;
pub mod getting_started;
pub mod maps;
pub mod nested_messages;
pub mod oneofs;
pub mod repeated_fields;
pub mod scalar_fields;
pub mod streaming;
