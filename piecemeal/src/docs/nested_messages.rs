//! Nested messages.
//!
//! Piecemeal handles nested messages using closure-based builders, which allows you to
//! build deeply nested structures without intermediate message structs.
//!
//! # Proto Definition
//!
//! Consider this proto with nested messages:
//!
//! ```proto
//! message Author {
//!     string name = 1;
//!     string email = 2;
//! }
//!
//! message Comment {
//!     string author_name = 1;
//!     string content = 2;
//!     int64 timestamp = 3;
//!     repeated Comment replies = 4;
//! }
//!
//! message Post {
//!     string title = 1;
//!     Author author = 3;
//!     repeated Comment comments = 5;
//! }
//! ```
//!
//! # Building Nested Messages
//!
//! Nested message fields use a closure-based API. The closure receives a builder for
//! the nested message:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder
//!     .title("Hi")?
//!     .author(|author_builder| {
//!         author_builder
//!             .name("Jane")?
//!             .email("j@x.io")?;
//!         Ok(())
//!     })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(
//!     output,
//!     // `title`, then `author` (field 3), whose length (14) is followed by its two fields.
//!     b"\x0a\x02Hi\x1a\x0e\x0a\x04Jane\x12\x06j@x.io",
//! );
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! The closure must return `Ok(())` on success. Errors from the nested builder's methods are
//! propagated using the `?` operator, and an error returned from the closure is returned by the
//! field method (see [Errors and Rollback](#errors-and-rollback)).
//!
//! # Why Closures?
//!
//! The closure-based design serves several purposes:
//!
//! 1. **Scope management**: The nested builder's lifetime is tied to the closure,
//!    so the nested message is complete -- and its length known -- before the parent continues.
//!
//! 2. **Memory efficiency**: The nested message's fields are encoded straight into the scratch
//!    writer, alongside the rest of the message, without creating intermediate data structures.
//!
//! 3. **Borrowing flexibility**: You can capture and use borrowed data from the
//!    surrounding scope without lifetime issues.
//!
//! 4. **Rollback**: The closure marks exactly what to discard if building the nested message fails.
//!
//! # Nested Within Nested
//!
//! The pattern works for arbitrarily deep nesting, including for recursive messages, like the `replies` to a
//! `Comment`:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.add_comments(|comment| {
//!     comment.content("First!")?.add_replies(|reply| {
//!         reply.content("Second.")?.add_replies(|reply| {
//!             reply.content("Third.")?;
//!             Ok(())
//!         })?;
//!         Ok(())
//!     })?;
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(
//!     output,
//!     b"\x2a\x1d\x12\x06First!\x22\x13\x12\x07Second.\x22\x08\x12\x06Third.",
//! );
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Since the closures can call functions, recursive data maps naturally onto recursive functions. A function writing a
//! message's fields can be generic over the scratch buffer type, `S`:
//!
//! ```
//! use std::io;
//!
//! use piecemeal::{ScratchBuffer, ScratchWriter};
//! use piecemeal::docs::blog::{CommentBuilder, PostBuilder};
//!
//! struct Thread {
//!     text: &'static str,
//!     replies: Vec<Thread>,
//! }
//!
//! fn write_comment<S: ScratchBuffer>(comment: &mut CommentBuilder<'_, S>, thread: &Thread) -> io::Result<()> {
//!     comment.content(thread.text)?;
//!     for reply in &thread.replies {
//!         comment.add_replies(|comment| write_comment(comment, reply))?;
//!     }
//!     Ok(())
//! }
//!
//! let thread = Thread {
//!     text: "First!",
//!     replies: vec![Thread {
//!         text: "Second.",
//!         replies: vec![Thread { text: "Third.", replies: vec![] }],
//!     }],
//! };
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.add_comments(|comment| write_comment(comment, &thread))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(
//!     output,
//!     b"\x2a\x1d\x12\x06First!\x22\x13\x12\x07Second.\x22\x08\x12\x06Third.",
//! );
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Each level of nesting costs a few bytes of bookkeeping in the scratch writer (to record where the nested message
//! starts and ends), and no other allocations.
//!
//! # Optional Nested Messages
//!
//! Message fields have *presence*, even in proto3: decoders can tell a message field that wasn't written from one
//! that was written with no fields set. Calling the field method always writes the field, even if the closure sets
//! nothing (which writes an empty message), so to leave a nested message out, don't call its method:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let author: Option<&str> = None;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.title("Anonymous")?;
//!
//! if let Some(name) = author {
//!     builder.author(|author| {
//!         author.name(name)?;
//!         Ok(())
//!     })?;
//! }
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x09Anonymous");
//!
//! // An empty `author` message is still written, with a length of zero.
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.author(|_| Ok(()))?;
//! output.clear();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x1a, 0x00]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Calling the method for a singular message field more than once writes the field more than once. Decoders merge
//! the messages, as if all of their fields had been written in a single message (so for scalar fields set in both,
//! the last value wins).
//!
//! # Errors and Rollback
//!
//! If the closure returns an error, the nested message is discarded -- its tag, and everything written to it,
//! including any messages nested within it -- and the field method returns the error. The parent builder is left as it
//! was before the call, so it can still be used, and finished:
//!
//! ```
//! use std::io;
//!
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.title("Hi")?;
//!
//! let result = builder.author(|author| {
//!     author.name("Jane")?;
//!     Err(io::Error::other("email lookup failed"))
//! });
//! assert!(result.is_err());
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x02Hi");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! This makes it possible to skip a nested message part way through, by returning an error and ignoring it in the
//! caller. Errors inside the closure that aren't returned from it (for example, ones discarded with `let _ = ...`)
//! don't roll anything back, so propagate them with `?`.
