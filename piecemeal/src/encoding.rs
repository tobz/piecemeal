//! Low-level Protocol Buffers encoding primitives.
//!
//! **Not part of the public API.** [`Encoder`] is re-exported from [`crate::__private`] for use by generated code and
//! benchmarks only. Keeping the encoding helpers off the public [`Writer`] trait means they can be added to, changed,
//! or removed without a semver-breaking release.

use std::io;

use crate::io::writer::{Writer, sealed::Sealed};

/// Encodes `v` as a varint, returning a buffer containing the encoding in its first `n` bytes, and `n`.
///
/// The first eight bytes of the encoding are accumulated in a register and stored all at once, rather than
/// byte-by-byte: storing individual bytes and then copying them out with wider loads defeats store-to-load forwarding,
/// which costs more than the encoding itself.
#[inline]
pub(crate) fn encode_varint(mut v: u64) -> ([u8; 16], usize) {
    let mut out = [0u8; 16];
    let mut lo = 0u64;
    let mut i = 0;
    while i < 8 {
        if v < 0x80 {
            lo |= v << (8 * i);
            out[..8].copy_from_slice(&lo.to_le_bytes());
            return (out, i + 1);
        }
        lo |= ((v & 0x7F) | 0x80) << (8 * i);
        v >>= 7;
        i += 1;
    }
    out[..8].copy_from_slice(&lo.to_le_bytes());

    // Values of 2^56 and above need a ninth, and possibly tenth, byte.
    if v < 0x80 {
        out[8] = v as u8;
        (out, 9)
    } else {
        out[8] = (v as u8) | 0x80;
        out[9] = (v >> 7) as u8;
        (out, 10)
    }
}

/// Protocol Buffers wire-format encoding operations.
///
/// Implemented for every [`Writer`] and for [`ScratchWriter`](crate::ScratchWriter). The only required method is
/// [`write_raw`](Self::write_raw); everything else is built on top of it, and each encoded value is written with a
/// single call to `write_raw`, so unbuffered sinks see one write per value rather than one per byte.
#[doc(hidden)]
pub trait Encoder {
    /// Writes all of `buf`.
    ///
    /// # Errors
    ///
    /// If the underlying sink fails, an error is returned.
    fn write_raw(&mut self, buf: &[u8]) -> io::Result<()>;

    /// Writes a varint, with a single call to [`write_raw`](Self::write_raw).
    #[inline(always)]
    fn write_varint(&mut self, v: u64) -> io::Result<()> {
        // Fast paths for one- and two-byte varints (all tags for field numbers up to 2047, and small values). Writing a
        // constant-length slice lets in-memory sinks like `Vec<u8>` inline the copy, rather than calling `memcpy`.
        if v < 1 << 7 {
            self.write_raw(&[v as u8])
        } else if v < 1 << 14 {
            self.write_raw(&[(v as u8) | 0x80, (v >> 7) as u8])
        } else {
            self.write_long_varint(v)
        }
    }

    /// Writes a varint of three or more bytes. Kept out of line, so that `write_varint` stays small enough to inline.
    #[doc(hidden)]
    #[inline(never)]
    fn write_long_varint(&mut self, v: u64) -> io::Result<()> {
        let (buf, n) = encode_varint(v);
        // As above, constant-length slices let in-memory sinks inline the copy.
        match n {
            3 => self.write_raw(&buf[..3]),
            4 => self.write_raw(&buf[..4]),
            5 => self.write_raw(&buf[..5]),
            6 => self.write_raw(&buf[..6]),
            7 => self.write_raw(&buf[..7]),
            8 => self.write_raw(&buf[..8]),
            9 => self.write_raw(&buf[..9]),
            _ => self.write_raw(&buf[..n]),
        }
    }

    /// Writes a tag, which represents both the field number and the wire type.
    #[inline]
    fn write_tag(&mut self, tag: u32) -> io::Result<()> {
        self.write_varint(u64::from(tag))
    }

    /// Writes an `int32`, sign-extended to 64 bits and encoded as a varint.
    #[inline]
    fn write_int32(&mut self, v: i32) -> io::Result<()> {
        self.write_varint(i64::from(v) as u64)
    }

    /// Writes an `int64`, encoded as a varint.
    #[inline]
    fn write_int64(&mut self, v: i64) -> io::Result<()> {
        self.write_varint(v as u64)
    }

    /// Writes a `uint32`, encoded as a varint.
    #[inline]
    fn write_uint32(&mut self, v: u32) -> io::Result<()> {
        self.write_varint(u64::from(v))
    }

    /// Writes a `uint64`, encoded as a varint.
    #[inline]
    fn write_uint64(&mut self, v: u64) -> io::Result<()> {
        self.write_varint(v)
    }

    /// Writes a `sint32`, zigzag-encoded as a varint.
    #[inline]
    fn write_sint32(&mut self, v: i32) -> io::Result<()> {
        self.write_varint(u64::from(((v << 1) ^ (v >> 31)) as u32))
    }

    /// Writes a `sint64`, zigzag-encoded as a varint.
    #[inline]
    fn write_sint64(&mut self, v: i64) -> io::Result<()> {
        self.write_varint(((v << 1) ^ (v >> 63)) as u64)
    }

    /// Writes a `fixed32` (little-endian `u32`).
    #[inline]
    fn write_fixed32(&mut self, v: u32) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes a `fixed64` (little-endian `u64`).
    #[inline]
    fn write_fixed64(&mut self, v: u64) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes an `sfixed32` (little-endian `i32`).
    #[inline]
    fn write_sfixed32(&mut self, v: i32) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes an `sfixed64` (little-endian `i64`).
    #[inline]
    fn write_sfixed64(&mut self, v: i64) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes a `float` (little-endian `f32`).
    #[inline]
    fn write_float(&mut self, v: f32) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes a `double` (little-endian `f64`).
    #[inline]
    fn write_double(&mut self, v: f64) -> io::Result<()> {
        self.write_raw(&v.to_le_bytes())
    }

    /// Writes a `bool` as a single byte: 1 for `true`, 0 for `false`.
    #[inline]
    fn write_bool(&mut self, v: bool) -> io::Result<()> {
        self.write_raw(&[u8::from(v)])
    }

    /// Writes an enum value, encoded like an `int32`.
    #[inline]
    fn write_enum(&mut self, v: i32) -> io::Result<()> {
        self.write_int32(v)
    }

    /// Writes `bytes`: the length as a varint, followed by the bytes themselves.
    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_varint(bytes.len() as u64)?;
        self.write_raw(bytes)
    }

    /// Writes a `string`: the length as a varint, followed by its UTF-8 bytes.
    #[inline]
    fn write_string(&mut self, s: &str) -> io::Result<()> {
        self.write_bytes(s.as_bytes())
    }

    /// Writes a tag, followed by whatever `write` writes.
    #[inline]
    fn write_with_tag<F>(&mut self, tag: u32, write: F) -> io::Result<()>
    where
        F: FnOnce(&mut Self) -> io::Result<()>,
        Self: Sized,
    {
        self.write_tag(tag)?;
        write(self)
    }
}

impl<W: Writer + ?Sized> Encoder for W {
    #[inline(always)]
    fn write_raw(&mut self, buf: &[u8]) -> io::Result<()> {
        Sealed::write_raw(self, buf)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{Encoder, encode_varint};

    /// Records every individual write, to check that values are written in a single call.
    #[derive(Default)]
    struct RecordingWriter {
        writes: Vec<Vec<u8>>,
    }

    impl io::Write for RecordingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.writes.push(buf.to_vec());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn reference_varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while v > 0x7F {
            out.push(((v as u8) & 0x7F) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
        out
    }

    #[test]
    fn encode_varint_matches_reference_at_every_width() {
        let mut values = vec![0, 1, 0x7F, 0x80, 300, u64::from(u32::MAX), u64::MAX];
        values.extend((0..64).map(|shift| 1u64 << shift));
        values.extend((1..64).map(|shift| (1u64 << shift) - 1));

        for v in values {
            let (buf, n) = encode_varint(v);
            assert!(n <= 10);
            assert_eq!(&buf[..n], reference_varint(v), "value {v}");
            assert_eq!(n, crate::helpers::sizeof_varint(v), "value {v}");

            let mut out = Vec::new();
            out.write_varint(v).unwrap();
            assert_eq!(out, reference_varint(v), "value {v}");
        }
    }

    #[test]
    fn varint_is_a_single_write() {
        let mut w = RecordingWriter::default();
        w.write_varint(1).unwrap();
        w.write_varint(300).unwrap();
        w.write_varint(u64::MAX).unwrap();
        w.write_int32(-1).unwrap();
        w.write_sint64(i64::MIN).unwrap();
        w.write_fixed64(1).unwrap();
        assert_eq!(w.writes.len(), 6);
        assert_eq!(w.writes[0], [0x01]);
        assert_eq!(w.writes[1], [0xAC, 0x02]);
        assert_eq!(w.writes[2].len(), 10);
        assert_eq!(w.writes[3].len(), 10);
        assert_eq!(w.writes[4].len(), 10);
        assert_eq!(w.writes[5], 1u64.to_le_bytes());
    }

    #[test]
    fn signed_encodings() {
        let mut out = Vec::new();
        out.write_int32(-1).unwrap();
        assert_eq!(
            out,
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]
        );

        out.clear();
        out.write_sint32(-1).unwrap();
        out.write_sint32(1).unwrap();
        out.write_sint32(i32::MIN).unwrap();
        assert_eq!(out, [0x01, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);

        out.clear();
        out.write_sint64(-2).unwrap();
        assert_eq!(out, [0x03]);
    }

    #[test]
    fn length_delimited_and_bool() {
        let mut out = Vec::new();
        out.write_string("hi").unwrap();
        out.write_bytes(&[]).unwrap();
        out.write_bool(true).unwrap();
        out.write_bool(false).unwrap();
        assert_eq!(out, [0x02, b'h', b'i', 0x00, 0x01, 0x00]);
    }
}
