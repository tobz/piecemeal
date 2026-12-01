//! Map fields.
//!
//! Piecemeal supports Protocol Buffers map fields with both scalar and message values.
//!
//! # Proto Definition
//!
//! ```proto
//! message Post {
//!     map<string, string> metadata = 6;
//!     map<string, Author> contributors = 15;
//! }
//! ```
//!
//! # Scalar-to-Scalar Maps
//!
//! Like repeated and nested message fields, map fields take a closure. The closure receives a [`GenericMapBuilder`],
//! and each call to [`write_entry`](crate::GenericMapBuilder::write_entry) writes one entry. The method returns the
//! parent builder, so calls can be chained:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder
//!     .metadata(|metadata| {
//!         metadata.write_entry("author", "Jane Doe")?;
//!         metadata.write_entry("category", "Technology")?;
//!         metadata.write_entry("language", "en")
//!     })?
//!     .title("My Post")?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! On the wire, a map is a repeated field of entry messages, each with the key as field 1 and the value as field 2.
//! Both are always written, even if they are default values:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.metadata(|metadata| metadata.write_entry("k", ""))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // Field 6, length 5: the key (field 1, "k"), and the value (field 2, "").
//! assert_eq!(output, b"\x32\x05\x0a\x01k\x12\x00");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! The method can be called more than once: each call adds more entries to the same map. Entries are written in the
//! order they're added, and keys aren't deduplicated: if the same key is written more than once, decoders keep the
//! last entry for it. A closure that writes no entries writes nothing.
//!
//! # Adding Entries from a Collection
//!
//! You can iterate over any collection to add map entries. Keys and values accept the same types as the corresponding
//! [repeated fields](super::repeated_fields#accepted-value-types), including references, so entries can be written
//! straight from a borrowed `HashMap<String, String>`:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//! use std::collections::HashMap;
//!
//! let mut meta: HashMap<String, String> = HashMap::new();
//! meta.insert("author".to_string(), "Jane".to_string());
//! meta.insert("version".to_string(), "1.0".to_string());
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.metadata(|metadata| {
//!     for (key, value) in &meta {
//!         // `key` and `value` are both `&String`
//!         metadata.write_entry(key, value)?;
//!     }
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Errors and Rollback
//!
//! If the closure returns an error, every entry it wrote is rolled back -- not just the last one -- and the error is
//! returned from the field method. The parent message stays valid, and can still be built and finished:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//! use std::io;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let result = builder.metadata(|metadata| {
//!     metadata.write_entry("author", "Jane Doe")?;
//!     Err(io::Error::other("lookup failed"))
//! });
//! assert!(result.is_err());
//!
//! // Nothing from the failed call was written.
//! builder.title("My Post")?;
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, b"\x0a\x07My Post");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Valid Map Key Types
//!
//! Protocol Buffers restricts map keys to certain types. The following are valid:
//!
//! - `bool`
//! - `int32`, `int64`, `uint32`, `uint64`
//! - `sint32`, `sint64`
//! - `fixed32`, `fixed64`, `sfixed32`, `sfixed64`
//! - `string`
//!
//! Notably, `float`, `double`, `bytes`, enums, and messages cannot be map keys (and `piecemeal-build` rejects maps
//! with such keys). Values can be of any type except another map, including enums and messages.
//!
//! # Scalar-to-Message Maps
//!
//! For maps whose values are messages, the closure receives a [`MessageMapBuilder`] instead. Its
//! [`write_entry`](crate::MessageMapBuilder::write_entry) takes the key and a second closure that builds the value
//! message, just like a [nested message](super::nested_messages) field:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.contributors(|contributors| {
//!     contributors.write_entry("editor", |author| {
//!         author.name("Jane Doe")?.email("jane@example.com")?;
//!         Ok(())
//!     })?;
//!     contributors.write_entry("reviewer", |author| {
//!         author.name("John Smith")?;
//!         Ok(())
//!     })
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! This builds each value message inline, without intermediate message structs. If the value's closure sets no
//! fields, the entry's value is an empty message. If it returns an error, the whole entry (key included) is rolled
//! back, and `write_entry` returns the error:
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
//! builder.contributors(|contributors| {
//!     contributors.write_entry("editor", |_| Ok(()))?;
//!
//!     // Skip a contributor whose details are unavailable, keeping the other entries.
//!     let result = contributors.write_entry("reviewer", |author| {
//!         author.name("John Smith")?;
//!         Err(io::Error::other("no email address"))
//!     });
//!     assert!(result.is_err());
//!     Ok(())
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // Field 15, holding the key "editor" and an empty `Author`.
//! assert_eq!(output, b"\x7a\x0a\x0a\x06editor\x12\x00");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! As with any builder, the code that populates each value can be moved into a function, including one that is generic
//! over the scratch buffer type:
//!
//! ```
//! use std::io;
//!
//! use piecemeal::{ScratchBuffer, ScratchWriter};
//! use piecemeal::docs::blog::{AuthorBuilder, PostBuilder};
//!
//! fn write_author<S: ScratchBuffer>(author: &mut AuthorBuilder<'_, S>, name: &str) -> io::Result<()> {
//!     author.name(name)?;
//!     Ok(())
//! }
//!
//! fn write_contributors<S: ScratchBuffer>(builder: &mut PostBuilder<'_, S>) -> io::Result<()> {
//!     builder.contributors(|contributors| {
//!         contributors.write_entry("editor", |author| write_author(author, "Jane Doe"))?;
//!         contributors.write_entry("reviewer", |author| write_author(author, "John Smith"))
//!     })?;
//!     Ok(())
//! }
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! write_contributors(&mut builder)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! [`GenericMapBuilder`]: crate::GenericMapBuilder
//! [`MessageMapBuilder`]: crate::MessageMapBuilder
