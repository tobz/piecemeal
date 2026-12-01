//! The output sink trait for finished messages.

use std::io;

pub(crate) mod sealed {
    use std::io;

    /// Prevents [`Writer`](super::Writer) from being implemented outside of this crate.
    pub trait Sealed {
        /// Writes all of `buf` to the sink.
        fn write_raw(&mut self, buf: &[u8]) -> io::Result<()>;
    }
}

/// An output sink that finished messages can be written to.
///
/// This is the bound on the `output` parameter of the generated `XBuilder::finish` and
/// `XBuilder::finish_length_delimited` methods. It is implemented for every type that implements [`std::io::Write`],
/// such as `Vec<u8>`, [`File`](std::fs::File), [`TcpStream`](std::net::TcpStream), or
/// [`BufWriter`](std::io::BufWriter), as well as `&mut W` and `Box<dyn Write>`.
///
/// # Sealed
///
/// This trait is sealed: it cannot be implemented outside of `piecemeal`, and it exposes no methods of its own. To
/// write messages to a custom destination, implement [`std::io::Write`] for it instead. Sealing it allows `piecemeal`
/// to change how values are encoded, or to add support for other kinds of sinks, without a breaking release.
///
/// ```
/// use std::io;
///
/// /// A sink that only counts bytes.
/// struct CountingSink(usize);
///
/// impl io::Write for CountingSink {
///     fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
///         self.0 += buf.len();
///         Ok(buf.len())
///     }
///
///     fn flush(&mut self) -> io::Result<()> {
///         Ok(())
///     }
/// }
///
/// fn assert_writer<W: piecemeal::Writer>() {}
/// assert_writer::<CountingSink>();
/// assert_writer::<&mut dyn io::Write>();
/// ```
///
/// Implementing `Writer` directly is not possible:
///
/// ```compile_fail
/// struct MySink;
///
/// impl piecemeal::Writer for MySink {}
/// ```
///
/// # Performance
///
/// Each encoded value is written with a single [`write_all`](std::io::Write::write_all) call, and a finished message
/// is written as one call per embedded-message length prefix plus one per contiguous run of bytes between them. When
/// writing directly to an unbuffered sink, such as a `File` or `TcpStream`, wrap it in a
/// [`BufWriter`](std::io::BufWriter) to avoid making a system call for each of those writes.
pub trait Writer: sealed::Sealed {}

impl<W: io::Write + ?Sized> sealed::Sealed for W {
    #[inline(always)]
    fn write_raw(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_all(buf)
    }
}

impl<W: io::Write + ?Sized> Writer for W {}
