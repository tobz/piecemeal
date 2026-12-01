//! Where messages are encoded: the [`ScratchWriter`](scratch::ScratchWriter) that builders write into, and the
//! [`Writer`](writer::Writer) outputs that finished messages are written to.

pub mod scratch;
pub mod writer;
