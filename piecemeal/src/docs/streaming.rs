//! Memory use, and streaming many messages.
//!
//! Piecemeal builds Protocol Buffers messages incrementally: each field is encoded as soon as its builder method is
//! called, straight from your data, without first building the message as Rust structs. This page explains what that
//! does (and doesn't) mean for memory use, and how to write many messages efficiently.
//!
//! # The Problem with Struct-Based Protobuf Libraries
//!
//! Most Protocol Buffers libraries generate struct-based message types:
//!
//! ```
//! // Traditional approach (not piecemeal)
//! struct MetricPayload {
//!     series: Vec<MetricSeries>,
//! }
//!
//! struct MetricSeries {
//!     name: String,
//!     points: Vec<MetricPoint>,
//! }
//!
//! struct MetricPoint {
//!     timestamp: i64,
//!     value: f64,
//! }
//! # let _ = MetricPayload { series: vec![MetricSeries { name: String::new(), points: vec![MetricPoint { timestamp: 0, value: 0.0 }] }] };
//! ```
//!
//! To encode data you already have in memory, it must first be converted into these structs:
//!
//! 1. **Duplicated data**: Every string is copied into an owned `String` (or the struct borrows it, with lifetimes
//!    threaded through every type), and every collection into a `Vec`.
//! 2. **Allocation cost**: Each nested `Vec` and `String` is a separate heap allocation.
//! 3. **Two passes**: The structs are built, then walked again to compute lengths and encode them.
//!
//! # How Piecemeal Solves This
//!
//! Piecemeal generates builders that encode each field as it is set:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::with_capacity(1024));
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // Each field is encoded into the scratch writer immediately, not stored
//! builder.title("My Post")?;
//! builder.content("This is the content...")?;
//!
//! // Nested messages are encoded incrementally too
//! builder.author(|author| {
//!     author.name("Jane")?;  // Encoded now
//!     author.email("jane@example.com")?;  // Encoded now
//!     Ok(())
//! })?;
//!
//! // Copy the encoded message to the output
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # What Is (and Isn't) Held in Memory
//!
//! Protocol Buffers writes the length of each embedded message *before* its contents:
//!
//! ```text
//! [tag][length varint][message bytes...]
//! ```
//!
//! But the length isn't known until every field of the embedded message has been written. So builders encode fields
//! into a [`ScratchWriter`], which records where each embedded message starts and ends (this is why nested messages
//! are written by closures: the end of the closure is the end of the message). When the top-level message is
//! finished, the scratch writer copies its contents to the output, inserting each embedded message's length in front
//! of it.
//!
//! So, while a message is being built, memory holds:
//!
//! - **The encoded top-level message**, in the scratch buffer. Piecemeal doesn't write anything to the output until
//!   `finish` is called, so the whole encoded message is buffered, however it's built. (It is only the *encoded*
//!   bytes, though, which are usually much smaller than the equivalent structs.)
//! - **A small record for each embedded message** (its offset and length), also in the scratch writer.
//! - **Your source data**, which piecemeal only borrows while each field is written.
//!
//! And memory doesn't hold intermediate message structs, owned copies of your strings and collections, or per-field
//! allocations. The payload of each field (such as the bytes of a string) is copied twice: once into the scratch
//! buffer, when its method is called, and once from there to the output, when the message is finished.
//!
//! The scratch writer keeps its allocations when it's finished, so **reuse one scratch writer for every message**:
//! after the first few messages, building a message doesn't allocate at all.
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! // Source data - could come from anywhere
//! struct BlogPost<'a> {
//!     title: &'a str,
//!     content: &'a str,
//!     tags: &'a [&'a str],
//! }
//!
//! // The caller owns the scratch writer, so it can be reused for every post.
//! fn serialize_post(
//!     scratch: &mut ScratchWriter<Vec<u8>>,
//!     post: &BlogPost,
//!     output: &mut Vec<u8>,
//! ) -> std::io::Result<()> {
//!     let mut builder = PostBuilder::new(scratch);
//!
//!     // All data is borrowed: no allocations for the content itself
//!     builder.title(post.title)?;
//!     builder.content(post.content)?;
//!     builder.tags(|tags| tags.add_many(post.tags))?;
//!
//!     builder.finish_length_delimited(output)
//! }
//!
//! let posts = [
//!     BlogPost { title: "Hello", content: "World", tags: &["rust", "protobuf"] },
//!     BlogPost { title: "Again", content: "More", tags: &[] },
//! ];
//!
//! let mut scratch = ScratchWriter::with_capacity(256);
//! let mut output = Vec::new();
//! for post in &posts {
//!     serialize_post(&mut scratch, post, &mut output)?;
//! }
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! If your data is too large to encode as a single message, encode it as many smaller messages instead (as described
//! below), so that only one of them is buffered at a time.
//!
//! # Streaming Many Messages
//!
//! A sequence of Protocol Buffers messages needs framing, so that a reader can tell where each one ends. The usual
//! convention is to prefix each message with its length, as a varint, which is what `finish_length_delimited` does
//! (prost decodes these with `decode_length_delimited`, and the Java library with `parseDelimitedFrom`).
//!
//! When writing to a file or socket, wrap it in a [`BufWriter`](std::io::BufWriter): `finish` writes each message in
//! several pieces (the length of each embedded message, and the bytes between them), which would otherwise each be a
//! separate system call. Together with a reused scratch writer, this writes any number of messages with a fixed amount of memory:
//!
//! ```
//! use std::io::{self, BufWriter, Write};
//!
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! struct User {
//!     name: String,
//!     age: i32,
//! }
//!
//! fn write_users(users: impl IntoIterator<Item = User>, output: impl Write) -> io::Result<()> {
//!     let mut output = BufWriter::new(output);
//!     let mut scratch = ScratchWriter::with_capacity(1024);
//!
//!     for user in users {
//!         let mut person = PersonBuilder::new(&mut scratch);
//!         person.name(&user.name)?.age(user.age)?;
//!         person.finish_length_delimited(&mut output)?;
//!     }
//!
//!     // Write out anything still buffered, and report any error doing so (which dropping the `BufWriter` would
//!     // ignore).
//!     output.flush()
//! }
//!
//! // `users` could be a database cursor, and the output a `File` or `TcpStream`.
//! let users = (0..3).map(|i| User { name: format!("user{i}"), age: 20 + i });
//! let mut file = Vec::new();
//! write_users(users, &mut file)?;
//!
//! // Each message is its length, then its contents.
//! assert_eq!(&file[..10], b"\x09\x0a\x05user0\x10\x14");
//! assert_eq!(file.len(), 30);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Use `finish` instead only when the output holds exactly one message, or the framing is provided some other way
//! (such as by a containing message, or a transport like gRPC). Writing several messages with `finish` to the same
//! output produces a single message, with all of their fields merged.
//!
//! # Writing to Any Output
//!
//! The `finish()` method writes to anything implementing the [`Writer`] trait, which
//! covers every type implementing [`std::io::Write`]: `Vec<u8>`, files, sockets,
//! `BufWriter`, `dyn Write`, and so on. [`Writer`] itself is sealed, so to write to
//! a custom destination, implement `std::io::Write` for it.
//!
//! `finish()` takes `&mut W` for any `W: Writer + ?Sized`, so a `&mut dyn Write` can be passed
//! straight through, and a function can be generic over the scratch buffer type:
//!
//! ```
//! use std::io::{self, Write};
//!
//! use piecemeal::{ScratchBuffer, ScratchWriter};
//! use piecemeal::docs::blog::PostBuilder;
//!
//! fn write_post<S: ScratchBuffer>(scratch: &mut ScratchWriter<S>, out: &mut dyn Write) -> io::Result<()> {
//!     let mut builder = PostBuilder::new(scratch);
//!     builder.title("Hello")?;
//!     builder.finish_length_delimited(out)
//! }
//!
//! let mut scratch = ScratchWriter::default();
//! let mut output = Vec::new();
//! write_post(&mut scratch, &mut output)?;
//! assert_eq!(output, [0x07, 0x0a, 0x05, b'H', b'e', b'l', b'l', b'o']);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! For example, to files and sockets (this example isn't run, as it needs a server to connect to):
//!
//! ```no_run
//! use std::{fs::File, io::{BufWriter, Write}, net::TcpStream};
//!
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//!
//! // Write a single message to a file.
//! let mut file = BufWriter::new(File::create("post.bin")?);
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.title("Hello, file")?;
//! builder.finish(&mut file)?;
//! file.flush()?;
//!
//! // Write length-delimited messages to a socket.
//! let mut socket = BufWriter::new(TcpStream::connect("127.0.0.1:9000")?);
//! for title in ["Hello", "network"] {
//!     let mut builder = PostBuilder::new(&mut scratch);
//!     builder.title(title)?;
//!     builder.finish_length_delimited(&mut socket)?;
//! }
//! socket.flush()?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! If writing to the output fails part way through, `finish` returns the error, and the output may have received
//! part of the message. The scratch writer is reset either way, so it can be used for the next message.
//!
//! # Processing Large Collections
//!
//! For large repeated fields, there's no need to collect the elements first: each element is encoded as it's
//! produced:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! // Imagine this comes from a database cursor or file
//! fn get_tags() -> impl Iterator<Item = String> {
//!     (1..=3).map(|i| format!("tag{i}"))
//! }
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.title("Post with many tags")?;
//!
//! // Each tag is encoded as it's produced: no `Vec<String>` needed
//! builder.tags(|tags| {
//!     for tag in get_tags() {
//!         tags.add(tag)?;
//!     }
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Reusing the Scratch Buffer
//!
//! Finishing a message empties the scratch writer (whether or not writing the output succeeded), keeping its
//! allocated capacity, so it's ready for the next message. Creating a top-level builder also empties it, discarding
//! anything left behind by a builder that was dropped without being finished:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::with_capacity(256));
//!
//! // First message
//! let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name("Alice")?.age(30)?;
//! let mut first = Vec::new();
//! builder.finish(&mut first)?;
//! assert!(scratch.is_empty());
//!
//! // An abandoned message...
//! let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name("Mallory")?;
//! drop(builder);
//!
//! // ...doesn't end up in the next one.
//! let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name("Bob")?.age(25)?;
//! let mut second = Vec::new();
//! builder.finish(&mut second)?;
//! assert_eq!(second, b"\x0a\x03Bob\x10\x19");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! A scratch writer can also borrow its buffer, since [`ScratchBuffer`](crate::ScratchBuffer) is
//! implemented for `&mut B`. This is handy when the buffer is owned elsewhere, such as by a pool:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::tutorial::PersonBuilder;
//!
//! let mut pooled: Vec<u8> = Vec::with_capacity(256);
//! let mut output = Vec::new();
//!
//! let mut scratch = ScratchWriter::new(&mut pooled);
//! let mut builder = PersonBuilder::new(&mut scratch);
//! builder.name("Alice")?.age(30)?;
//! builder.finish(&mut output)?;
//! drop(scratch);
//!
//! // The buffer, and its capacity, are still ours.
//! assert!(pooled.is_empty() && pooled.capacity() >= 256);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! A scratch writer holds one message at a time. To build messages concurrently (for example, on several threads),
//! give each its own scratch writer.
//!
//! [`ScratchWriter`]: crate::ScratchWriter
//! [`Writer`]: crate::Writer
