//! The scratch writer that messages are encoded into before they are finished, and the buffers backing it.

use std::{fmt, io};

use crate::helpers::sizeof_varint;

use super::writer::Writer;
use crate::encoding::Encoder;

/// A scratch buffer.
///
/// Scratch buffers are used to temporarily write message fields as a message is being built, so that it can be written
/// in its entirety to an output stream later. `Vec<u8>` is the usual choice, but this trait can be implemented for
/// custom buffers (for example, a pooled or size-capped buffer).
///
/// # Contract
///
/// Bytes are written to the buffer through its [`io::Write`] implementation, which must append them, in order, to the
/// end of the buffer. [`as_slice`](Self::as_slice) must return everything written since the buffer was last cleared
/// (or truncated), and [`truncate`](Self::truncate) is used by [`ScratchWriter`] to roll back partially-written fields
/// when an error occurs. If `write` returns an error, the error is propagated to the caller of the builder method.
///
/// `ScratchBuffer` is also implemented for `&mut B`, for any scratch buffer `B`, so that a buffer owned elsewhere (for
/// example, by a pool) can back a [`ScratchWriter`] without being moved into it.
///
/// Only [`as_slice`](Self::as_slice) and [`truncate`](Self::truncate) are required; the remaining methods have default
/// implementations in terms of them.
///
/// # Errors
///
/// A failed write makes the builder method that caused it return the error. If that method was called in a closure
/// given to a field method (for an embedded message, repeated field, map, or oneof) and the closure returns the error,
/// everything the closure wrote is rolled back, so the enclosing message stays valid. A failed write of a singular field
/// directly on a top-level builder may leave part of the field behind, though, so that message should be abandoned:
/// creating its next top-level builder resets the scratch writer.
///
/// # Example
///
/// A scratch buffer that limits the size of the messages written to it:
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::tutorial; }
/// use std::io;
///
/// use piecemeal::{ScratchBuffer, ScratchWriter};
///
/// struct CappedBuffer {
///     bytes: Vec<u8>,
///     cap: usize,
/// }
///
/// impl io::Write for CappedBuffer {
///     fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
///         if self.bytes.len() + buf.len() > self.cap {
///             return Err(io::Error::other("message too large"));
///         }
///         self.bytes.extend_from_slice(buf);
///         Ok(buf.len())
///     }
///
///     fn flush(&mut self) -> io::Result<()> {
///         Ok(())
///     }
/// }
///
/// impl ScratchBuffer for CappedBuffer {
///     fn as_slice(&self) -> &[u8] {
///         &self.bytes
///     }
///
///     fn truncate(&mut self, len: usize) {
///         self.bytes.truncate(len);
///     }
/// }
///
/// let mut scratch = ScratchWriter::new(CappedBuffer { bytes: Vec::new(), cap: 16 });
/// # #[cfg(feature = "__docs")] {
/// use protos::tutorial::GreetingBuilder;
///
/// let mut greeting = GreetingBuilder::new(&mut scratch);
/// greeting.message("Hi")?;
///
/// // The embedded message doesn't fit, so it is rolled back, leaving the rest of the message intact.
/// let result = greeting.sender(|sender| {
///     sender.name("a name too long to fit")?;
///     Ok(())
/// });
/// assert!(result.is_err());
///
/// let mut output = Vec::new();
/// greeting.finish(&mut output)?;
/// assert_eq!(output, b"\x0a\x02Hi");
/// # }
/// # Ok::<(), io::Error>(())
/// ```
pub trait ScratchBuffer: io::Write {
    /// Extracts a slice containing the entire buffer.
    fn as_slice(&self) -> &[u8];

    /// Shortens the buffer, keeping the first `len` bytes and dropping the rest.
    ///
    /// If `len` is greater than or equal to the buffer's current length, this must have no effect.
    fn truncate(&mut self, len: usize);

    /// Returns the number of bytes currently in the buffer.
    ///
    /// Defaults to `self.as_slice().len()`.
    #[inline]
    fn len(&self) -> usize {
        self.as_slice().len()
    }

    /// Returns `true` if the buffer contains no bytes.
    #[inline]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Clears the buffer, removing all bytes.
    ///
    /// Defaults to `self.truncate(0)`. Implementations should retain their allocated capacity, so that it can be
    /// reused for the next message.
    #[inline]
    fn clear(&mut self) {
        self.truncate(0);
    }
}

impl ScratchBuffer for Vec<u8> {
    #[inline]
    fn as_slice(&self) -> &[u8] {
        self
    }

    #[inline]
    fn truncate(&mut self, len: usize) {
        Vec::truncate(self, len);
    }

    #[inline]
    fn len(&self) -> usize {
        Vec::len(self)
    }

    #[inline]
    fn clear(&mut self) {
        Vec::clear(self);
    }
}

impl<B: ScratchBuffer + ?Sized> ScratchBuffer for &mut B {
    #[inline]
    fn as_slice(&self) -> &[u8] {
        (**self).as_slice()
    }

    #[inline]
    fn truncate(&mut self, len: usize) {
        (**self).truncate(len);
    }

    #[inline]
    fn len(&self) -> usize {
        (**self).len()
    }

    #[inline]
    fn is_empty(&self) -> bool {
        (**self).is_empty()
    }

    #[inline]
    fn clear(&mut self) {
        (**self).clear();
    }
}

/// The state of a [`ScratchWriter`] at some point, which it can be rolled back to.
#[derive(Clone, Copy)]
pub(crate) struct Snapshot {
    len: usize,
    markers: usize,
    total_len_bytes: usize,
    generation: u64,
}

/// A length-delimited message opened by [`ScratchWriter::open_message`], which must be closed by
/// [`ScratchWriter::close_message`].
#[must_use]
pub(crate) struct OpenMessage {
    start_len: usize,
    start_total_len_bytes: usize,
    generation: u64,
    marker_idx: usize,
}

struct LengthMarker {
    offset: usize,
    len: u64,
}

impl fmt::Debug for LengthMarker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.offset, self.len)
    }
}

/// A scratch writer.
///
/// When encoding messages, each message needs to be able to specify its own length -- the number of overall bytes in
/// the message -- before any of the message content itself. This is hard to do when building messages one field at a
/// time, since not all fields (and their individual sizes) can be known beforehand.
///
/// We compensate for this by writing into a scratch buffer, a temporary buffer where we can write messages, and their
/// individual fields, without needing to worry about their length. However, this alone is not sufficient for properly
/// writing out the final encoded message, and `ScratchWriter<B>` provides the logic to calculate these lengths and then
/// insert them at proper locations in the final encoded message as it is written to an output stream.
///
/// Generated builders mark where each embedded message starts and ends, so that its length can be calculated and stored
/// for final assembly afterwards. When a builder is finished (e.g. `XBuilder::finish`), the scratch buffer is written to
/// the output stream, while the length markers are used to know when to write the length of each message in between
/// subslices of the scratch buffer.
///
/// # Reuse and error semantics
///
/// A single `ScratchWriter` is meant to be reused across many messages, to amortize the cost of its allocations:
///
/// - If a closure passed to a builder method (for an embedded message, repeated field, map entry, or oneof) returns an
///   error, everything written during that call (including the field tag) is rolled back, so the enclosing message
///   remains valid and can continue to be built, or be finished.
/// - Finishing a builder always resets the writer, whether it succeeds or fails. If it fails, the output may have
///   received a partial message, but the scratch writer itself is ready for the next message.
/// - If a builder is dropped without being finished, its bytes remain in the scratch writer. Generated top-level
///   builder constructors (`XBuilder::new`) call [`reset`](Self::reset), so stale state is never emitted into the next
///   message. [`reset`](Self::reset) can also be called directly to discard an abandoned message.
///
/// A scratch writer holds one message at a time: each top-level builder borrows it mutably until it is finished (or
/// dropped). To build several messages at once, for example on several threads, use one scratch writer for each.
///
/// # Example
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::tutorial; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> std::io::Result<()> {
/// use piecemeal::ScratchWriter;
/// use protos::tutorial::PersonBuilder;
///
/// // Pre-size the buffer for the largest expected message, and reuse it for every message.
/// let mut scratch = ScratchWriter::with_capacity(1024);
/// let mut output = Vec::new();
///
/// for (name, age) in [("Alice", 30), ("Bob", 25)] {
///     let mut person = PersonBuilder::new(&mut scratch);
///     person.name(name)?.age(age)?;
///     person.finish_length_delimited(&mut output)?;
/// }
///
/// // Finishing a message leaves the scratch writer empty, ready for the next one.
/// assert!(scratch.is_empty());
/// assert_eq!(output, b"\x09\x0a\x05Alice\x10\x1e\x07\x0a\x03Bob\x10\x19");
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
pub struct ScratchWriter<B> {
    buffer: B,
    total_len_bytes: usize,

    // Length markers, stored in pre-order: a marker is pushed when a message starts and its length is filled in when
    // the message ends. This keeps markers sorted by offset (with ties ordered outer-before-inner), and lets us roll
    // back by simply truncating.
    len_markers: Vec<LengthMarker>,

    // Incremented every time the writer is reset, so that tracked regions can detect being reset (or finished) by the
    // closure they are running, in which case their saved offsets no longer refer to anything.
    generation: u64,
}

impl ScratchWriter<Vec<u8>> {
    /// Creates a new `ScratchWriter` backed by a `Vec<u8>` with at least the given capacity.
    ///
    /// Pre-sizing the scratch buffer to roughly the size of the largest expected message avoids reallocating it while
    /// the first few messages are built.
    ///
    /// ```
    /// use piecemeal::ScratchWriter;
    ///
    /// let writer = ScratchWriter::with_capacity(4096);
    /// assert!(writer.is_empty());
    /// assert!(writer.get_ref().capacity() >= 4096);
    /// ```
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self::new(Vec::with_capacity(capacity))
    }
}

impl Default for ScratchWriter<Vec<u8>> {
    /// Creates a new `ScratchWriter` backed by an empty `Vec<u8>`, equivalent to `ScratchWriter::new(Vec::new())`.
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl<B: ScratchBuffer> ScratchWriter<B> {
    /// Creates a new `ScratchWriter<B>` backed by the given buffer.
    ///
    /// Any existing contents of `buffer` are cleared, but its capacity is kept, so a buffer can be reused (for
    /// example, taken from a pool and returned to it with [`into_inner`](Self::into_inner)).
    ///
    /// ```
    /// use piecemeal::ScratchWriter;
    ///
    /// // Owned by the scratch writer.
    /// let writer = ScratchWriter::new(Vec::with_capacity(512));
    /// let buffer: Vec<u8> = writer.into_inner();
    /// assert!(buffer.capacity() >= 512);
    ///
    /// // Borrowed from elsewhere.
    /// let mut buffer = buffer;
    /// let writer = ScratchWriter::new(&mut buffer);
    /// assert!(writer.is_empty());
    /// ```
    #[must_use]
    pub fn new(mut buffer: B) -> Self {
        buffer.clear();
        Self {
            buffer,
            total_len_bytes: 0,
            len_markers: Vec::new(),
            generation: 0,
        }
    }

    /// Returns `true` if nothing has been written since the scratch writer was created or last reset.
    ///
    /// Finishing an empty scratch writer writes nothing (or, with `finish_length_delimited`, just a zero length).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty() && self.len_markers.is_empty()
    }

    /// Returns a reference to the underlying scratch buffer.
    ///
    /// The buffer holds the in-progress message *without* the lengths of embedded messages, which are only inserted
    /// when the message is finished, so its contents are generally not a valid encoding on their own. This is mostly
    /// useful for inspecting the buffer's capacity or other properties of a custom [`ScratchBuffer`].
    #[must_use]
    pub fn get_ref(&self) -> &B {
        &self.buffer
    }

    /// Consumes the scratch writer, returning the underlying scratch buffer.
    ///
    /// Any partially-built message is left in the buffer as-is; see [`get_ref`](Self::get_ref) for why its contents
    /// are generally not a valid encoding. This allows the buffer's allocation to be reclaimed (e.g. returned to a
    /// pool); passing it to [`ScratchWriter::new`] again clears it.
    #[must_use]
    pub fn into_inner(self) -> B {
        self.buffer
    }

    /// Resets the scratch writer, discarding any partially-built message.
    ///
    /// This has no effect on the allocated capacity of the underlying buffer. Generated top-level builders reset the
    /// scratch writer when they are created and when they are finished, so this is only needed to release the contents
    /// of an abandoned message early, or before calling [`into_inner`](Self::into_inner).
    ///
    /// ```
    /// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::tutorial; }
    /// # #[cfg(feature = "__docs")]
    /// # fn main() -> std::io::Result<()> {
    /// use piecemeal::ScratchWriter;
    /// use protos::tutorial::PersonBuilder;
    ///
    /// let mut scratch = ScratchWriter::new(Vec::new());
    ///
    /// // A builder that is dropped without being finished leaves its message behind.
    /// let mut person = PersonBuilder::new(&mut scratch);
    /// person.name("abandoned")?;
    /// drop(person);
    /// assert!(!scratch.is_empty());
    ///
    /// scratch.reset();
    /// assert!(scratch.is_empty());
    /// # Ok(())
    /// # }
    /// # #[cfg(not(feature = "__docs"))] fn main() {}
    /// ```
    pub fn reset(&mut self) {
        self.buffer.clear();
        self.total_len_bytes = 0;
        self.len_markers.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Writes a length-delimited field with the given tag, whose contents are written by `f`.
    ///
    /// The length of the contents does not need to be known in advance: it is calculated after `f` returns and
    /// inserted when the scratch writer is [finished](Self::finish).
    ///
    /// # Errors
    ///
    /// If `f` returns an error, or writing the tag fails, the error is returned and everything written by this call --
    /// including the tag -- is rolled back, leaving the scratch writer in the same state as before the call.
    pub(crate) fn write_message_field<F>(&mut self, tag: u32, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
    {
        self.with_rollback(|this| {
            this.write_tag(tag)?;
            this.track_message_inner(f)
        })
    }

    /// Writes a length-delimited field with the given tag, whose contents are written by `f`, omitting the field
    /// entirely if `f` writes nothing.
    ///
    /// This is used for packed repeated fields, where an empty packed record carries no information: if `f` succeeds
    /// without writing any bytes, the tag (and the length that would have followed it) are rolled back, as if this
    /// method had never been called.
    ///
    /// # Errors
    ///
    /// Same as [`write_message_field`](Self::write_message_field): on error, everything written by this call is rolled
    /// back.
    pub(crate) fn write_nonempty_message_field<F>(&mut self, tag: u32, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
    {
        let snapshot = self.snapshot();

        self.write_message_field(tag, f)?;

        // On success, the marker pushed by this call is at `snapshot.markers` (as `f` can't have reset the writer
        // without `write_message_field` failing). A zero length means `f` wrote no bytes and no submessages.
        if self.len_markers[snapshot.markers].len == 0 {
            debug_assert_eq!(self.len_markers.len(), snapshot.markers + 1);
            self.rollback(snapshot);
        }
        Ok(())
    }

    /// Tracks the given operation as a length-delimited message.
    ///
    /// The length of everything written by `f` will be inserted, as a varint, before those bytes when the scratch
    /// writer is [finished](Self::finish). Callers are responsible for writing the field tag beforehand; prefer
    /// [`write_message_field`](Self::write_message_field), which also rolls back the tag on error.
    ///
    /// # Errors
    ///
    /// If `f` returns an error, the error is returned and everything written by `f` is rolled back, leaving the scratch
    /// writer in the same state as before the call.
    pub(crate) fn track_message<F>(&mut self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
    {
        self.with_rollback(|this| this.track_message_inner(f))
    }

    /// Runs `f`, rolling back everything it wrote if it returns an error.
    ///
    /// This is used by generated builders to make closure-taking field methods (repeated fields, oneofs) atomic: either
    /// the closure succeeds, or the scratch writer is left in the same state as before the call.
    ///
    /// If `f` resets or finishes this scratch writer and then returns an error, there is no prior state left to restore,
    /// so the scratch writer is reset instead.
    ///
    /// # Errors
    ///
    /// If `f` returns an error, it is returned unchanged after rolling back.
    pub(crate) fn with_rollback<F>(&mut self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
    {
        let snapshot = self.snapshot();
        let result = f(self);
        if result.is_err() {
            self.rollback(snapshot);
        }
        result
    }

    /// Captures the current state of the scratch writer, so that it can later be restored with
    /// [`rollback`](Self::rollback).
    #[inline]
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            len: self.buffer.len(),
            markers: self.len_markers.len(),
            total_len_bytes: self.total_len_bytes,
            generation: self.generation,
        }
    }

    /// Restores the scratch writer to the state captured by `snapshot`, discarding everything written since.
    ///
    /// If the scratch writer was reset (or finished) since the snapshot was taken, there is no prior state left to
    /// restore, so the scratch writer is reset instead.
    pub(crate) fn rollback(&mut self, snapshot: Snapshot) {
        if self.generation == snapshot.generation {
            self.buffer.truncate(snapshot.len);
            self.len_markers.truncate(snapshot.markers);
            self.total_len_bytes = snapshot.total_len_bytes;
        } else {
            // The saved offsets refer to a message that no longer exists.
            self.reset();
        }
    }

    /// Starts tracking everything written from now on as a length-delimited message, until the returned message is
    /// passed to [`close_message`](Self::close_message).
    ///
    /// Callers are responsible for writing the field tag beforehand, and for rolling back (via
    /// [`snapshot`](Self::snapshot) and [`rollback`](Self::rollback)) if anything fails before the message is closed.
    #[inline]
    pub(crate) fn open_message(&mut self) -> OpenMessage {
        let start_len = self.buffer.len();

        // Reserve our length marker up front so that markers stay in offset order.
        let marker_idx = self.len_markers.len();
        self.len_markers.push(LengthMarker {
            offset: start_len,
            len: 0,
        });

        OpenMessage {
            start_len,
            start_total_len_bytes: self.total_len_bytes,
            generation: self.generation,
            marker_idx,
        }
    }

    /// Stops tracking the given message, recording its length.
    ///
    /// # Errors
    ///
    /// If the scratch writer was reset (or finished) since the message was opened, an error is returned, as the
    /// message no longer exists. Nothing is rolled back.
    #[inline]
    pub(crate) fn close_message(&mut self, message: OpenMessage) -> io::Result<()> {
        // If the writer was reset (directly, or by finishing it), our marker and saved offsets are gone.
        if self.generation != message.generation {
            return Err(reset_while_tracking());
        }

        // Calculate the number of bytes written since the message was opened, along with how many length bytes will
        // need to be written for any submessages. We use that to work backwards to determine how many additional bytes
        // (for the yet-be-written length markers) we need to add to our _own_ length marker.
        let total_len_bytes_delta = self.total_len_bytes - message.start_total_len_bytes;
        let len_delta = (self.buffer.len() - message.start_len) + total_len_bytes_delta;
        self.total_len_bytes += sizeof_varint(len_delta as u64);
        self.len_markers[message.marker_idx].len = len_delta as u64;

        Ok(())
    }

    fn track_message_inner<F>(&mut self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
    {
        let message = self.open_message();
        f(self)?;
        self.close_message(message)
    }

    /// Finalizes the scratch buffer, writing it to the given writer.
    ///
    /// This will write out the scratch buffer to the given writer, inserting the necessary length markers for embedded
    /// messages as needed.
    ///
    /// The scratch writer is always [reset](Self::reset) afterwards, whether or not writing succeeded.
    ///
    /// # Errors
    ///
    /// If there is an error writing the scratch buffer into the given writer, an error will be returned. In that case,
    /// `writer` may have received a partial message.
    pub(crate) fn finish<W>(&mut self, writer: &mut W) -> io::Result<()>
    where
        W: Writer + ?Sized,
    {
        let result = self.write_to(writer, false);
        self.reset();
        result
    }

    /// Finalizes the scratch buffer, writing it to the given writer prefixed with its total length as a varint.
    ///
    /// Otherwise identical to [`finish`](Self::finish).
    ///
    /// # Errors
    ///
    /// If there is an error writing the scratch buffer into the given writer, an error will be returned. In that case,
    /// `writer` may have received a partial message.
    pub(crate) fn finish_length_delimited<W>(&mut self, writer: &mut W) -> io::Result<()>
    where
        W: Writer + ?Sized,
    {
        let result = self.write_to(writer, true);
        self.reset();
        result
    }

    fn write_to<W>(&self, writer: &mut W, write_length_delimiter: bool) -> io::Result<()>
    where
        W: Writer + ?Sized,
    {
        let mut start = 0;
        let buf = self.buffer.as_slice();

        // If requested, write the overall length for the scratch buffer, before we iterate any length markers.
        if write_length_delimiter {
            let total_len = self.total_len_bytes + buf.len();
            writer.write_varint(total_len as u64)?;
        }

        // Process all of the collected length markers, in order.
        //
        // We write all data from the scratch buffer that comes between the last marker (or 0) and the current marker,
        // then the length value itself, and then update our start offset to process the next length marker in the same
        // way.
        for &LengthMarker { offset, len } in &self.len_markers {
            let sub_buf = &buf[start..offset];
            if !sub_buf.is_empty() {
                writer.write_raw(sub_buf)?;
            }
            writer.write_varint(len)?;
            start = offset;
        }

        // Write whatever of the scratch buffer remains after the last length marker.
        let final_sub_buf = &buf[start..];
        if !final_sub_buf.is_empty() {
            writer.write_raw(final_sub_buf)?;
        }

        Ok(())
    }
}

/// The error returned when a tracked message is closed after the scratch writer was reset. Kept out of line, as it
/// never happens in practice, so that `close_message` stays small enough to inline.
#[cold]
#[inline(never)]
fn reset_while_tracking() -> io::Error {
    io::Error::other("scratch writer was reset or finished while a message was being tracked")
}

impl<B: ScratchBuffer> Encoder for ScratchWriter<B> {
    #[inline]
    fn write_raw(&mut self, buf: &[u8]) -> io::Result<()> {
        self.buffer.write_all(buf)
    }
}

impl<B: ScratchBuffer> fmt::Debug for ScratchWriter<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScratchWriter")
            .field("buffer_len", &self.buffer.len())
            .field("total_len_bytes", &self.total_len_bytes)
            .field("marker_count", &self.len_markers.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encoding::Encoder, helpers::tag, types::WireType};

    fn varint_field(field_number: u32) -> u32 {
        tag(field_number, WireType::Varint)
    }

    fn msg_field(field_number: u32) -> u32 {
        tag(field_number, WireType::LengthDelimited)
    }

    fn get_length_delimited_buf(buf: &[u8]) -> Vec<u8> {
        let len = buf.len();
        let mut len_buf = Vec::new();
        len_buf.write_varint(len as u64).unwrap();
        len_buf.write_raw(buf).unwrap();
        len_buf
    }

    #[test]
    fn sequential() {
        // Our imaginary message struct looks like this highly-compressed pseudo-definition:
        //
        // message A { B b, C c } message B { int64 a } message C { int64 a }
        //
        // We approximate writing out message A by writing out the two embedded submessages in order.
        //
        // Our goal is to end up with an equivalent output as if we used the generated message structs directly and
        // serialized message A, both with and without the varint length delimiter.

        // Create a reusable writer closure so we can generate the same message structure with and without the length
        // delimiter:
        let msg_writer = |w: &mut ScratchWriter<Vec<u8>>| {
            // write: total len bytes = 0
            // finish: total len bytes = 2

            // Start writing A->b:
            w.write_tag(msg_field(1)).unwrap();
            w.track_message(|w| {
                // Write B->a:
                w.write_with_tag(varint_field(1), |w| w.write_uint64(666))
            })
            .unwrap();

            // write: total len bytes = 1
            // finish: total len bytes = 1

            // Start writing A->c:
            w.write_tag(msg_field(2)).unwrap();
            w.track_message(|w| {
                // Write C->a:
                w.write_with_tag(varint_field(1), |w| w.write_uint64(999))
            })
            .unwrap();

            // write: total len bytes = 2
            // finish: total len bytes = 0
        };

        let mut writer = ScratchWriter::new(Vec::new());

        // Write the message without the length delimiter and make sure it's right:
        msg_writer(&mut writer);
        let mut actual_no_delimiter = Vec::new();
        writer.finish(&mut actual_no_delimiter).unwrap();

        let expected_no_delimiter = &[0x0a, 0x03, 0x08, 0x9a, 0x05, 0x12, 0x03, 0x08, 0xe7, 0x07];
        assert_eq!(&expected_no_delimiter[..], &actual_no_delimiter[..]);

        // Write the message with the length delimiter and make sure it's right:
        msg_writer(&mut writer);
        let mut actual_delimiter = Vec::new();
        writer
            .finish_length_delimited(&mut actual_delimiter)
            .unwrap();

        let expected_delimiter = get_length_delimited_buf(expected_no_delimiter);
        assert_eq!(&expected_delimiter[..], &actual_delimiter[..]);
    }

    #[test]
    fn nested() {
        // Our imaginary message struct looks like this highly-compressed pseudo-definition:
        //
        // message A { int64 a, int64 b, B c } message B { int64 a, int64 b, C c } message C { int64 a, int64 b }
        //
        // We approximate writing out message A, and all of its subfields, which then includes message B and all of its
        // subfields, and so on.
        //
        // Our goal is to end up with an equivalent output as if we used the generated message structs directly and
        // serialized message A, both with and without the varint length delimiter.

        // Create a reusable writer closure so we can generate the same message structure with and without the length
        // delimiter:
        let msg_writer = |w: &mut ScratchWriter<Vec<u8>>| {
            // Write A->a and A->b and then start writing A->c:
            w.write_with_tag(varint_field(1), |w| w.write_uint64(42))
                .unwrap();
            w.write_with_tag(varint_field(2), |w| w.write_uint64(369))
                .unwrap();
            w.write_tag(msg_field(3)).unwrap();
            w.track_message(|w| {
                // Write B->a and B->b and then start writing B->c:
                w.write_with_tag(varint_field(1), |w| w.write_uint64(27))
                    .unwrap();
                w.write_with_tag(varint_field(2), |w| w.write_uint64(309))
                    .unwrap();
                w.write_tag(msg_field(3)).unwrap();
                w.track_message(|w| {
                    // Write C->a and C->b:
                    w.write_with_tag(varint_field(1), |w| w.write_uint64(88))
                        .unwrap();
                    w.write_with_tag(varint_field(2), |w| w.write_uint64(365))
                })
            })
            .unwrap();
        };

        let mut writer = ScratchWriter::new(Vec::new());

        // Write the message without the length delimiter and make sure it's right:
        msg_writer(&mut writer);
        let mut actual_no_delimiter = Vec::new();
        writer.finish(&mut actual_no_delimiter).unwrap();

        let expected_no_delimiter = &[
            0x08, 0x2a, 0x10, 0xf1, 0x02, 0x1a, 0x0c, 0x08, 0x1b, 0x10, 0xb5, 0x02, 0x1a, 0x05,
            0x08, 0x58, 0x10, 0xed, 0x02,
        ];
        assert_eq!(&expected_no_delimiter[..], &actual_no_delimiter[..]);

        // Write the message with the length delimiter and make sure it's right:
        msg_writer(&mut writer);
        let mut actual_delimiter = Vec::new();
        writer
            .finish_length_delimited(&mut actual_delimiter)
            .unwrap();

        let expected_delimiter = get_length_delimited_buf(expected_no_delimiter);
        assert_eq!(&expected_delimiter[..], &actual_delimiter[..]);
    }

    /// Writes a simple message `A { B b = 1; int64 c = 2; }` where `B { int64 a = 1; }`.
    fn write_simple<B: ScratchBuffer>(w: &mut ScratchWriter<B>) {
        w.write_message_field(msg_field(1), |w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(666))
        })
        .unwrap();
        w.write_with_tag(varint_field(2), |w| w.write_uint64(1))
            .unwrap();
    }

    const SIMPLE_EXPECTED: &[u8] = &[0x0a, 0x03, 0x08, 0x9a, 0x05, 0x10, 0x01];

    fn finish_to_vec(w: &mut ScratchWriter<Vec<u8>>) -> Vec<u8> {
        let mut out = Vec::new();
        w.finish(&mut out).unwrap();
        out
    }

    fn assert_empty(w: &ScratchWriter<Vec<u8>>) {
        assert!(w.buffer.is_empty());
        assert!(w.len_markers.is_empty());
        assert_eq!(w.total_len_bytes, 0);
    }

    /// A writer that fails after accepting a fixed number of write calls.
    struct FailingWriter {
        remaining_ok: usize,
        written: Vec<u8>,
    }

    impl io::Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.remaining_ok == 0 {
                return Err(io::Error::other("injected failure"));
            }
            self.remaining_ok -= 1;
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_message_field_matches_manual_tag_and_track() {
        let mut manual = ScratchWriter::new(Vec::new());
        manual.write_tag(msg_field(1)).unwrap();
        manual
            .track_message(|w| w.write_with_tag(varint_field(1), |w| w.write_uint64(666)))
            .unwrap();
        manual
            .write_with_tag(varint_field(2), |w| w.write_uint64(1))
            .unwrap();

        let mut helper = ScratchWriter::new(Vec::new());
        write_simple(&mut helper);

        assert_eq!(finish_to_vec(&mut manual), SIMPLE_EXPECTED);
        assert_eq!(finish_to_vec(&mut helper), SIMPLE_EXPECTED);
    }

    #[test]
    fn new_clears_existing_buffer_contents() {
        let mut w = ScratchWriter::new(vec![0xde, 0xad, 0xbe, 0xef]);
        assert_empty(&w);
        write_simple(&mut w);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn nested_error_rolls_back_field_including_tag() {
        let mut w = ScratchWriter::new(Vec::new());
        w.write_with_tag(varint_field(3), |w| w.write_uint64(7))
            .unwrap();
        let before_len = w.buffer.len();

        // An error deep inside nested messages rolls back the whole outer field, including its tag.
        let err = w
            .write_message_field(msg_field(4), |w| {
                w.write_with_tag(varint_field(1), |w| w.write_uint64(1))?;
                w.write_message_field(msg_field(2), |w| {
                    w.write_with_tag(varint_field(1), |w| w.write_uint64(300))?;
                    Err(io::Error::other("boom"))
                })
            })
            .unwrap_err();
        assert_eq!(err.to_string(), "boom");
        assert_eq!(w.buffer.len(), before_len);
        assert!(w.len_markers.is_empty());
        assert_eq!(w.total_len_bytes, 0);

        // The message can continue to be built, and is encoded correctly.
        write_simple(&mut w);
        let mut expected = vec![0x18, 0x07];
        expected.extend_from_slice(SIMPLE_EXPECTED);
        assert_eq!(finish_to_vec(&mut w), expected);

        // And the writer is reusable afterwards.
        write_simple(&mut w);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn caught_inner_error_keeps_outer_message_valid() {
        let mut w = ScratchWriter::new(Vec::new());

        // The inner field fails and is rolled back, but the outer closure swallows the error and keeps going.
        w.write_message_field(msg_field(1), |w| {
            let result = w.write_message_field(msg_field(5), |w| {
                w.write_with_tag(varint_field(1), |w| w.write_uint64(300))?;
                Err(io::Error::other("boom"))
            });
            assert!(result.is_err());
            w.write_with_tag(varint_field(1), |w| w.write_uint64(666))
        })
        .unwrap();
        w.write_with_tag(varint_field(2), |w| w.write_uint64(1))
            .unwrap();

        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn track_message_error_rolls_back() {
        let mut w = ScratchWriter::new(Vec::new());
        w.write_tag(msg_field(1)).unwrap();
        let after_tag = w.buffer.len();
        w.track_message(|w| {
            w.track_message(|w| w.write_with_tag(varint_field(1), |w| w.write_uint64(1)))?;
            Err(io::Error::other("boom"))
        })
        .unwrap_err();

        // Only the bytes written inside the tracked region are removed; the tag is the caller's responsibility.
        assert_eq!(w.buffer.len(), after_tag);
        assert!(w.len_markers.is_empty());
        assert_eq!(w.total_len_bytes, 0);
    }

    #[test]
    fn reset_discards_abandoned_message() {
        let mut w = ScratchWriter::new(Vec::new());

        // Simulate a builder that was dropped mid-message, without calling `finish`.
        w.write_message_field(msg_field(9), |w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(12345))
        })
        .unwrap();
        w.reset();
        assert_empty(&w);

        write_simple(&mut w);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn finish_resets_state_on_error() {
        // Fail at every possible write call, and make sure the scratch writer is always reset and reusable.
        for remaining_ok in 0..8 {
            for delimited in [false, true] {
                let mut w = ScratchWriter::new(Vec::new());
                write_simple(&mut w);

                let mut failing = FailingWriter {
                    remaining_ok,
                    written: Vec::new(),
                };
                let result = if delimited {
                    w.finish_length_delimited(&mut failing)
                } else {
                    w.finish(&mut failing)
                };
                assert_empty(&w);

                if result.is_ok() {
                    let mut expected = Vec::new();
                    if delimited {
                        expected.push(SIMPLE_EXPECTED.len() as u8);
                    }
                    expected.extend_from_slice(SIMPLE_EXPECTED);
                    assert_eq!(failing.written, expected);
                }

                write_simple(&mut w);
                assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
            }
        }
    }

    #[test]
    fn finish_with_empty_nested_messages() {
        // A { repeated A a = 1; }: an empty child, then a child containing an empty child.
        let mut w = ScratchWriter::new(Vec::new());
        w.write_message_field(msg_field(1), |_| Ok(())).unwrap();
        w.write_message_field(msg_field(1), |w| {
            w.write_message_field(msg_field(1), |_| Ok(()))
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), &[0x0a, 0x00, 0x0a, 0x02, 0x0a, 0x00]);
    }

    #[test]
    fn finish_orders_markers_at_same_offset_outer_first() {
        // Tracked regions without tags start at the same offset; the outer length must be written first.
        let mut w = ScratchWriter::new(Vec::new());
        w.track_message(|w| {
            w.track_message(|w| w.write_with_tag(varint_field(1), |w| w.write_uint64(1)))
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), &[0x03, 0x02, 0x08, 0x01]);
    }

    #[test]
    fn reset_inside_tracked_closure_is_an_error_and_leaves_writer_reset() {
        let mut w = ScratchWriter::new(Vec::new());
        w.write_message_field(msg_field(1), |w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(1))
        })
        .unwrap();
        assert_eq!(w.total_len_bytes, 1);

        // Resetting from within the closure invalidates the field being tracked. The stale `total_len_bytes` from
        // before the call must not be restored over the now-empty buffer.
        let err = w
            .write_message_field(msg_field(2), |w| {
                w.reset();
                Ok(())
            })
            .unwrap_err();
        assert!(err.to_string().contains("reset or finished"));
        assert_empty(&w);

        w.write_with_tag(varint_field(1), |w| w.write_uint64(1))
            .unwrap();
        let mut out = Vec::new();
        w.finish_length_delimited(&mut out).unwrap();
        assert_eq!(out, &[0x02, 0x08, 0x01]);
    }

    #[test]
    fn reset_then_rewrite_inside_tracked_closure_is_detected() {
        let mut w = ScratchWriter::new(Vec::new());
        w.write_with_tag(varint_field(1), |w| w.write_uint64(1))
            .unwrap();

        // After resetting, the closure writes enough bytes (and a nested message) that offset- and count-based checks
        // alone would pass, and the outer marker index would then point at the nested message's marker.
        let err = w
            .write_message_field(msg_field(3), |w| {
                w.reset();
                w.write_with_tag(varint_field(1), |w| w.write_uint64(1))?;
                w.write_message_field(msg_field(3), |w| {
                    w.write_with_tag(varint_field(1), |w| w.write_uint64(5))
                })
            })
            .unwrap_err();
        assert!(err.to_string().contains("reset or finished"));
        assert_empty(&w);

        write_simple(&mut w);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn finish_inside_tracked_closure_is_detected() {
        let mut w = ScratchWriter::new(Vec::new());
        let mut sink = Vec::new();
        w.track_message(|w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(1))?;
            w.finish(&mut sink)
        })
        .unwrap_err();
        assert_empty(&w);
    }

    #[test]
    fn with_rollback_rolls_back_untracked_writes_on_error() {
        let mut w = ScratchWriter::new(Vec::new());
        write_simple(&mut w);
        let before_len = w.buffer.len();
        let before_markers = w.len_markers.len();
        let before_total_len_bytes = w.total_len_bytes;

        let err = w
            .with_rollback(|w| {
                w.write_with_tag(varint_field(7), |w| w.write_uint64(300))?;
                w.write_message_field(msg_field(8), |w| {
                    w.write_with_tag(varint_field(1), |w| w.write_uint64(1))
                })?;
                Err(io::Error::other("boom"))
            })
            .unwrap_err();
        assert_eq!(err.to_string(), "boom");
        assert_eq!(w.buffer.len(), before_len);
        assert_eq!(w.len_markers.len(), before_markers);
        assert_eq!(w.total_len_bytes, before_total_len_bytes);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);

        // On success, everything written is kept.
        w.with_rollback(|w| {
            write_simple(w);
            Ok(())
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);
    }

    #[test]
    fn write_nonempty_message_field_omits_empty_fields() {
        let mut w = ScratchWriter::new(Vec::new());
        write_simple(&mut w);
        let before_len = w.buffer.len();
        let before_markers = w.len_markers.len();
        let before_total_len_bytes = w.total_len_bytes;

        // Writing nothing leaves no trace: no tag, no length marker.
        w.write_nonempty_message_field(msg_field(9), |_| Ok(()))
            .unwrap();
        assert_eq!(w.buffer.len(), before_len);
        assert_eq!(w.len_markers.len(), before_markers);
        assert_eq!(w.total_len_bytes, before_total_len_bytes);
        assert_eq!(finish_to_vec(&mut w), SIMPLE_EXPECTED);

        // Writing something behaves exactly like `write_message_field`.
        w.write_nonempty_message_field(msg_field(9), |w| w.write_uint64(300))
            .unwrap();
        let mut expected = ScratchWriter::new(Vec::new());
        expected
            .write_message_field(msg_field(9), |w| w.write_uint64(300))
            .unwrap();
        assert_eq!(finish_to_vec(&mut w), finish_to_vec(&mut expected));

        // An empty submessage is not "nothing": it's written, as is its (empty) parent.
        w.write_nonempty_message_field(msg_field(9), |w| {
            w.write_message_field(msg_field(1), |_| Ok(()))
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), [0x4a, 0x02, 0x0a, 0x00]);

        // Errors roll back as usual.
        w.write_nonempty_message_field(msg_field(9), |w| {
            w.write_uint64(1)?;
            Err(io::Error::other("boom"))
        })
        .unwrap_err();
        assert_empty(&w);
    }

    /// A minimal custom scratch buffer: only the required methods, plus `io::Write`.
    #[derive(Default)]
    struct MinimalBuffer {
        bytes: Vec<u8>,
        writes: usize,
    }

    impl io::Write for MinimalBuffer {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl ScratchBuffer for MinimalBuffer {
        fn as_slice(&self) -> &[u8] {
            &self.bytes
        }

        fn truncate(&mut self, len: usize) {
            self.bytes.truncate(len);
        }
    }

    #[test]
    fn custom_scratch_buffer_with_only_required_methods() {
        let mut w = ScratchWriter::new(MinimalBuffer {
            bytes: vec![0xFF; 3],
            writes: 0,
        });
        // `new` clears existing contents through the default `clear`.
        assert!(w.buffer.is_empty());

        // Rollback goes through `truncate`.
        w.write_message_field(msg_field(1), |w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(1))?;
            Err(io::Error::other("boom"))
        })
        .unwrap_err();
        assert_eq!(w.buffer.len(), 0);

        write_simple(&mut w);
        let mut out = Vec::new();
        w.finish(&mut out).unwrap();
        assert_eq!(out, SIMPLE_EXPECTED);
        assert!(ScratchBuffer::is_empty(&w.buffer));
    }

    #[test]
    fn scratch_buffer_write_errors_propagate() {
        struct FullBuffer;

        impl io::Write for FullBuffer {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("full"))
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        impl ScratchBuffer for FullBuffer {
            fn as_slice(&self) -> &[u8] {
                &[]
            }

            fn truncate(&mut self, _: usize) {}
        }

        let mut w = ScratchWriter::new(FullBuffer);
        let err = w
            .write_with_tag(varint_field(1), |w| w.write_uint64(1))
            .unwrap_err();
        assert_eq!(err.to_string(), "full");
    }

    #[test]
    fn each_encoded_value_is_a_single_write() {
        let mut w = ScratchWriter::new(MinimalBuffer::default());
        w.write_tag(varint_field(1)).unwrap();
        w.write_uint64(u64::MAX).unwrap();
        w.write_sint64(i64::MIN).unwrap();
        assert_eq!(w.buffer.writes, 3);
        assert_eq!(w.buffer.len(), 1 + 10 + 10);
    }

    #[test]
    fn finish_writes_runs_and_prefixes_not_bytes() {
        /// Counts write calls, like an unbuffered `File` or `TcpStream` would see syscalls.
        #[derive(Default)]
        struct CountingWriter {
            calls: usize,
            bytes: Vec<u8>,
        }

        impl io::Write for CountingWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.calls += 1;
                self.bytes.extend_from_slice(buf);
                Ok(buf.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        // A message whose embedded message is longer than 127 bytes, so its length prefix is a multi-byte varint.
        let mut w = ScratchWriter::new(Vec::new());
        w.write_message_field(msg_field(1), |w| {
            w.write_with_tag(msg_field(1), |w| w.write_bytes(&[0xAB; 200]))
        })
        .unwrap();

        let mut out = CountingWriter::default();
        w.finish_length_delimited(&mut out).unwrap();
        // Overall length prefix, the outer tag, the embedded length prefix, then the rest: four writes, rather than
        // one per byte of each varint.
        assert_eq!(out.calls, 4);
        assert_eq!(out.bytes.len(), 2 + 1 + 2 + 1 + 2 + 200);
        assert_eq!(&out.bytes[..6], [0xCE, 0x01, 0x0a, 0xCB, 0x01, 0x0a]);
    }

    #[test]
    fn writer_accepts_trait_objects_and_references() {
        let mut w = ScratchWriter::new(Vec::new());
        let mut out = Vec::new();

        write_simple(&mut w);
        {
            let mut dyn_out: &mut dyn io::Write = &mut out;
            w.finish(&mut dyn_out).unwrap();
        }
        write_simple(&mut w);
        let mut boxed: Box<dyn io::Write> = Box::new(Vec::new());
        w.finish(&mut boxed).unwrap();
        write_simple(&mut w);
        w.finish(&mut io::BufWriter::new(&mut out)).unwrap();

        assert_eq!(out, [SIMPLE_EXPECTED, SIMPLE_EXPECTED].concat());
    }

    #[test]
    fn finish_accepts_unsized_writers() {
        // A `&mut dyn Write` parameter can be passed straight through, without a double reference.
        fn finish_to(w: &mut ScratchWriter<Vec<u8>>, out: &mut dyn io::Write) -> io::Result<()> {
            w.finish(out)
        }
        fn finish_ld_to(w: &mut ScratchWriter<Vec<u8>>, out: &mut dyn io::Write) -> io::Result<()> {
            w.finish_length_delimited(out)
        }

        let mut w = ScratchWriter::new(Vec::new());
        let mut out = Vec::new();
        write_simple(&mut w);
        finish_to(&mut w, &mut out).unwrap();
        write_simple(&mut w);
        finish_ld_to(&mut w, &mut out).unwrap();

        assert_eq!(
            out,
            [SIMPLE_EXPECTED, &get_length_delimited_buf(SIMPLE_EXPECTED)].concat()
        );
    }

    #[test]
    fn borrowed_scratch_buffer() {
        // A borrowed buffer (e.g. one owned by a pool) can back a scratch writer without being moved into it.
        let mut pooled = vec![0xFFu8; 16];
        let capacity = pooled.capacity();
        {
            let mut w = ScratchWriter::new(&mut pooled);
            assert!(w.is_empty());
            write_simple(&mut w);
            let mut out = Vec::new();
            w.finish(&mut out).unwrap();
            assert_eq!(out, SIMPLE_EXPECTED);

            // Rollback goes through the borrowed buffer too.
            w.with_rollback(|w| {
                w.write_tag(varint_field(1))?;
                Err(io::Error::other("boom"))
            })
            .unwrap_err();
            assert!(w.is_empty());
        }
        assert!(pooled.is_empty());
        assert_eq!(pooled.capacity(), capacity);

        // Also through a trait object.
        let mut buf = Vec::new();
        let dyn_buf: &mut dyn ScratchBuffer = &mut buf;
        let mut w = ScratchWriter::new(dyn_buf);
        write_simple(&mut w);
        assert!(!w.get_ref().is_empty());
    }

    #[test]
    fn constructors_and_accessors() {
        let w = ScratchWriter::default();
        assert!(w.is_empty());
        assert!(w.get_ref().is_empty());

        let mut w = ScratchWriter::with_capacity(128);
        assert!(w.is_empty());
        assert!(w.get_ref().capacity() >= 128);

        w.write_tag(varint_field(1)).unwrap();
        assert!(!w.is_empty());
        assert_eq!(w.get_ref().as_slice(), [0x08]);

        w.reset();
        assert!(w.is_empty());

        // A tracked message with no contents is still something to finish (a zero length).
        w.track_message(|_| Ok(())).unwrap();
        assert!(w.get_ref().is_empty());
        assert!(!w.is_empty());

        w.reset();
        w.write_tag(varint_field(1)).unwrap();
        let buf = w.into_inner();
        assert_eq!(buf, [0x08]);
        assert!(ScratchWriter::new(buf).is_empty());
    }

    #[test]
    fn debug_shows_lengths_and_marker_count_only() {
        let mut w = ScratchWriter::new(Vec::new());
        w.write_message_field(msg_field(1), |w| {
            w.write_with_tag(varint_field(1), |w| w.write_uint64(0xAB))
        })
        .unwrap();

        assert_eq!(
            format!("{w:?}"),
            "ScratchWriter { buffer_len: 4, total_len_bytes: 1, marker_count: 1 }"
        );
    }
}
