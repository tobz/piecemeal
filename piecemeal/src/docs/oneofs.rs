//! Oneof fields.
//!
//! Piecemeal supports Protocol Buffers oneof fields, which represent mutually exclusive
//! options where only one field can be set at a time.
//!
//! # Proto Definition
//!
//! ```proto
//! message Post {
//!     oneof featured_media {
//!         string image_url = 8;
//!         string video_url = 9;
//!         Gallery gallery = 20;
//!     }
//! }
//!
//! message Gallery {
//!     repeated string image_urls = 1;
//!     string caption = 2;
//! }
//! ```
//!
//! # Setting Oneof Fields
//!
//! Oneof fields use a closure-based API that provides a specialized builder with methods
//! for each variant.
//!
//! The oneof builder type is generated next to the message's builder, and named after both the
//! message and the oneof: `featured_media` on `Post` becomes `PostFeaturedMediaOneOfBuilder`.
//! This means messages in the same package can each have a oneof with the same name. You rarely
//! need to name the type, since the closure argument's type is inferred. If the closure returns
//! an error, everything it wrote is rolled back, and the message builder can continue to be used.
//!
//! The oneof builder is passed to the closure **by value**, and each variant method consumes it,
//! so the closure can set at most one variant (see [Only One Variant](#only-one-variant)).
//!
//! For example:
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
//!     .featured_media(|media| {
//!         media.image_url("a.jpg")
//!     })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! // A oneof member is written just like an ordinary field (here, field 8).
//! assert_eq!(output, b"\x0a\x02Hi\x42\x05a.jpg");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Or choose a different variant:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder
//!     .title("Post with Video")?
//!     .featured_media(|media| {
//!         media.video_url("https://example.com/video.mp4")
//!     })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Oneof with Message Variants
//!
//! When a oneof contains message types, the member's method takes a closure that populates the
//! message, just like a singular message field. The closure's error (if any) is returned by the
//! member's method, and so by the closure given to the oneof method, which rolls the member back:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.featured_media(|media| {
//!     media.gallery(|gallery| {
//!         gallery
//!             .image_urls(|urls| urls.add_many(["a.jpg", "b.jpg"]))?
//!             .caption("Trip")?;
//!         Ok(())
//!     })
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(
//!     output,
//!     // Field 20 (a two-byte tag), length 20, then the `Gallery` message's fields.
//!     b"\xa2\x01\x14\x0a\x05a.jpg\x0a\x05b.jpg\x12\x04Trip",
//! );
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Conditional Variant Selection
//!
//! Since you have control flow within the closure, you can choose variants dynamically:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! enum MediaType {
//!     Image(String),
//!     Video(String),
//! }
//!
//! let media = MediaType::Image("https://example.com/photo.jpg".to_string());
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.title("Dynamic Media Post")?;
//!
//! builder.featured_media(|m| {
//!     match &media {
//!         MediaType::Image(url) => m.image_url(url),
//!         MediaType::Video(url) => m.video_url(url),
//!     }
//! })?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Omitting Oneof Fields
//!
//! Oneofs are optional. If you don't call the oneof method, no variant is set:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! // No featured_media set
//! builder.title("Text-only Post")?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Only One Variant
//!
//! Protocol Buffers oneofs are designed so only one variant can be set. Since each variant method
//! consumes the oneof builder, trying to set a second variant in the same closure is a compile-time
//! error:
//!
//! ```compile_fail,E0382
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//!
//! builder.featured_media(|m| {
//!     m.image_url("img.jpg")?;
//!     m.video_url("vid.mp4") // error: use of moved value: `m`
//! })?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! The closure may also set no variant at all (for example, if none applies), in which case
//! nothing is written, just as if the oneof method had not been called.
//!
//! Oneof members have presence, so setting one to its default value (such as an empty string) is
//! meaningful, and the member is written:
//!
//! ```
//! use piecemeal::ScratchWriter;
//! use piecemeal::docs::blog::PostBuilder;
//!
//! let mut scratch = ScratchWriter::new(Vec::new());
//! let mut builder = PostBuilder::new(&mut scratch);
//! builder.featured_media(|media| media.video_url(""))?;
//!
//! let mut output = Vec::new();
//! builder.finish(&mut output)?;
//! assert_eq!(output, [0x4a, 0x00]);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Calling the oneof method itself more than once still writes each chosen variant, like calling a
//! scalar setter twice writes the field twice; decoders keep only the last one (per the Protocol
//! Buffers specification).
