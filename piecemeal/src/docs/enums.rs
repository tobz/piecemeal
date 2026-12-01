//! Enum types.
//!
//! Piecemeal generates Rust enums for Protocol Buffers enum types, providing type-safe
//! usage in your code.
//!
//! # Proto Definition
//!
//! ```proto
//! enum PostStatus {
//!     DRAFT = 0;
//!     PUBLISHED = 1;
//!     ARCHIVED = 2;
//! }
//!
//! message Post {
//!     PostStatus status = 7;
//! }
//! ```
//!
//! # Generated Enum
//!
//! Piecemeal generates a Rust enum with the same variants (along with docs for each):
//!
//! ```
//! #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
//! #[repr(i32)]
//! pub enum PostStatus {
//!     DRAFT = 0,
//!     PUBLISHED = 1,
//!     ARCHIVED = 2,
//! }
//! # // Check that this matches the enum actually generated for `blog.PostStatus`.
//! # fn has_derives<T: std::fmt::Debug + Clone + Copy + PartialEq + Eq + std::hash::Hash>() {}
//! # has_derives::<piecemeal::docs::blog::PostStatus>();
//! # use piecemeal::docs::blog::PostStatus as Generated;
//! # for (ours, generated) in [
//! #     (PostStatus::DRAFT, Generated::DRAFT),
//! #     (PostStatus::PUBLISHED, Generated::PUBLISHED),
//! #     (PostStatus::ARCHIVED, Generated::ARCHIVED),
//! # ] {
//! #     assert_eq!(ours as i32, generated as i32);
//! #     assert_eq!(format!("{ours:?}"), format!("{generated:?}"));
//! # }
//! # assert_eq!(size_of::<Generated>(), size_of::<i32>());
//! ```
//!
//! The enum is `#[repr(i32)]`, with each variant's discriminant set to its number in the `.proto` file, so `as i32`
//! gives the value that's written on the wire. It also implements:
//!
//! - [`Enumeration`](crate::Enumeration), which is what lets it be written to fields (including repeated and map
//!   fields).
//! - `Default`, returning the first value in the `.proto` file (which, in `proto3`, is always the zero value).
//! - `TryFrom<i32>` and `From<PostStatus> for i32`, and the methods `as_str_name` and `from_str_name`; see
//!   [Enum Conversions](#enum-conversions).
//!
//! ## Variant Names
//!
//! Variant names are the value names from the `.proto` file, **verbatim**: Piecemeal doesn't convert them to
//! `CamelCase`, and doesn't strip prefixes like `STATUS_` from `STATUS_ACTIVE`. This keeps the Rust names identical to
//! the names in your `.proto` files (and in the Protocol Buffers text and JSON formats), so they're easy to search for,
//! and adding a value to an enum can never change the Rust name of another one.
//!
//! The only exception is names that are Rust keywords, which become raw identifiers (e.g. `type` becomes `r#type`),
//! or get a trailing underscore if Rust doesn't allow them as raw identifiers (e.g. `Self` becomes `Self_`). The
//! string conversions below always use the original `.proto` names.
//!
//! # Using Enums
//!
//! Use the generated enum directly when setting enum fields:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::{PostBuilder, PostStatus};
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder
//!     .title("My Draft Post")?
//!     .status(PostStatus::DRAFT)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Enum setters are generic, accepting anything the field's [`Enum`] marker accepts: the enum itself, a reference to it,
//! or a raw `i32`. Raw values are useful for values that have no variant in the generated enum, such as values of an
//! open proto3 enum that were added to the schema after the code was generated, or values forwarded from elsewhere:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::{PostBuilder, PostStatus};
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let status = PostStatus::PUBLISHED;
//! builder.status(&status)?;
//!
//! // A value from a newer version of the schema, with no variant in `PostStatus`.
//! let upstream_value: i32 = 3;
//! builder.status(upstream_value)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x38, 0x01, 0x38, 0x03]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! The same values are accepted by repeated and map fields with enum values. Repeated enum fields are packed, like
//! other numeric repeated fields; for the field `repeated PostStatus status_history = 19;`:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::{PostBuilder, PostStatus};
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! let history = vec![PostStatus::DRAFT, PostStatus::PUBLISHED];
//! builder.status_history(|statuses| {
//!     statuses.add_many(&history)?;
//!     statuses.add(PostStatus::ARCHIVED)?;
//!     statuses.add(7)
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // One packed record (field 19, length 4), holding all four values.
//! assert_eq!(output, [0x9a, 0x01, 0x04, 0, 1, 2, 7]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Since the setter is generic, its argument needs a type of its own: `builder.status(PostStatus::default())` works,
//! but `builder.status(Default::default())` doesn't, as the setter can't tell which type to default.
//!
//! [`Enum`]: crate::types::protobuf::Enum
//!
//! # Enum Conversions
//!
//! ## Integers
//!
//! Generated enums implement `TryFrom<i32>`, which fails with [`UnknownEnumValue`] if the integer isn't the number of
//! any variant, and `From<Self> for i32`:
//!
//! ```
//! use piecemeal::UnknownEnumValue;
//! use piecemeal::docs::blog::PostStatus;
//!
//! assert_eq!(PostStatus::try_from(1), Ok(PostStatus::PUBLISHED));
//! assert_eq!(PostStatus::try_from(999), Err(UnknownEnumValue(999)));
//!
//! assert_eq!(i32::from(PostStatus::ARCHIVED), 2);
//! assert_eq!(PostStatus::ARCHIVED as i32, 2);
//! ```
//!
//! There's deliberately no infallible `From<i32>`: silently mapping unknown values to a default would hide bugs. If
//! that's what you want, say so explicitly:
//!
//! ```
//! use piecemeal::docs::blog::PostStatus;
//!
//! let status = PostStatus::try_from(999).unwrap_or_default();
//! assert_eq!(status, PostStatus::DRAFT);
//! ```
//!
//! ## Names
//!
//! `as_str_name` returns a value's name as written in the `.proto` file, and `from_str_name` looks a value up by that
//! name, returning `None` for unknown names:
//!
//! ```
//! use piecemeal::docs::blog::PostStatus;
//!
//! assert_eq!(PostStatus::PUBLISHED.as_str_name(), "PUBLISHED");
//!
//! assert_eq!(PostStatus::from_str_name("PUBLISHED"), Some(PostStatus::PUBLISHED));
//! assert_eq!(PostStatus::from_str_name("published"), None);
//! ```
//!
//! # Aliases
//!
//! With `option allow_alias = true;`, an enum can give several names to the same number. A Rust enum can't have two
//! variants with the same discriminant, so only the first name for each number becomes a variant; every later name
//! becomes an associated constant equal to that variant. For example, given:
//!
//! ```proto
//! enum Visibility {
//!     option allow_alias = true;
//!
//!     VISIBILITY_UNSPECIFIED = 0;
//!     VISIBILITY_PUBLIC = 1;
//!     VISIBILITY_LISTED = 1;
//!     VISIBILITY_PRIVATE = 2;
//!     VISIBILITY_REDACTED = -1;
//! }
//! ```
//!
//! the generated enum has the variants `VISIBILITY_UNSPECIFIED`, `VISIBILITY_PUBLIC`, `VISIBILITY_PRIVATE`, and
//! `VISIBILITY_REDACTED`, and an associated constant `VISIBILITY_LISTED`, equal to `VISIBILITY_PUBLIC`:
//!
//! ```
//! use piecemeal::docs::blog::Visibility;
//!
//! assert_eq!(Visibility::VISIBILITY_LISTED, Visibility::VISIBILITY_PUBLIC);
//!
//! // Aliases can be used anywhere the variant can, including as patterns.
//! fn is_public(visibility: Visibility) -> bool {
//!     matches!(visibility, Visibility::VISIBILITY_LISTED)
//! }
//! assert!(is_public(Visibility::VISIBILITY_PUBLIC));
//!
//! // `from_str_name` accepts aliases, and `as_str_name` returns the first name for a number.
//! assert_eq!(Visibility::from_str_name("VISIBILITY_LISTED"), Some(Visibility::VISIBILITY_PUBLIC));
//! assert_eq!(Visibility::VISIBILITY_LISTED.as_str_name(), "VISIBILITY_PUBLIC");
//! ```
//!
//! (Matching on both an alias and its variant is an unreachable pattern, since they're the same value.)
//!
//! Without `allow_alias`, two names with the same number are an error, just like with `protoc`.
//!
//! # Negative Values
//!
//! Enum values may be negative. Like negative `int32` values, they are encoded as ten-byte varints (sign-extended to
//! 64 bits), as the Protocol Buffers specification requires:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::{PostBuilder, Visibility};
//!
//! assert_eq!(Visibility::VISIBILITY_REDACTED as i32, -1);
//! assert_eq!(Visibility::try_from(-1), Ok(Visibility::VISIBILITY_REDACTED));
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.visibility(Visibility::VISIBILITY_REDACTED)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // The tag of field 17, then -1 as a ten-byte varint.
//! assert_eq!(output, [0x88, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # The Zero Value
//!
//! In proto3, the first value of every enum must have the number 0 (`piecemeal-build` rejects enums whose first value
//! doesn't), and that value is the default: decoders read an enum field that wasn't written as the zero value. As
//! with other fields, piecemeal writes the zero value if you set it explicitly; just don't call the method if you
//! want to leave it out:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::{PostBuilder, PostStatus};
//!
//! assert_eq!(PostStatus::default(), PostStatus::DRAFT);
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.status(PostStatus::DRAFT)?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x38, 0x00]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Convention is to name this value something like `UNKNOWN` or `UNSPECIFIED`, and prefix every value with the
//! enum's name (as enum values are scoped like siblings of the enum, so two enums in the same package can't both have a
//! value named `UNSPECIFIED`):
//!
//! ```proto
//! enum Status {
//!     STATUS_UNSPECIFIED = 0;
//!     STATUS_ACTIVE = 1;
//!     STATUS_INACTIVE = 2;
//! }
//! ```
//!
//! # Using Enums with Match
//!
//! Since the generated enums derive `Copy`, `Clone`, `PartialEq`, `Eq`, and `Hash`, you can match on them, pass them
//! around freely, and use them as `HashMap` keys:
//!
//! ```
//! use piecemeal::docs::blog::PostStatus;
//!
//! fn describe_status(status: PostStatus) -> &'static str {
//!     match status {
//!         PostStatus::DRAFT => "This post is a draft",
//!         PostStatus::PUBLISHED => "This post is live",
//!         PostStatus::ARCHIVED => "This post has been archived",
//!     }
//! }
//!
//! assert_eq!(describe_status(PostStatus::PUBLISHED), "This post is live");
//!
//! let mut counts = std::collections::HashMap::new();
//! *counts.entry(PostStatus::DRAFT).or_insert(0) += 1;
//! assert_eq!(counts[&PostStatus::DRAFT], 1);
//! ```
//!
//! [`UnknownEnumValue`]: crate::UnknownEnumValue
