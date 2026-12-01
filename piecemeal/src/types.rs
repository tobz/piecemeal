//! Traits and types describing how values are encoded.
//!
//! Most code never needs to name anything in this module: generated builders take ordinary Rust values. The [marker
//! types](protobuf) in [`protobuf`] appear in the signatures of the builders for repeated and map fields, and determine
//! which Rust values those fields accept; [`Enumeration`] is implemented by generated enums.

use ::std::fmt;

mod private {
    use std::io;

    use crate::{encoding::Encoder, helpers::tag};

    pub trait Sealed {}

    /// The encoding logic behind [`ProtobufValue`](super::ProtobufValue).
    ///
    /// Every `Encode<T>` impl has a matching `ProtobufValue<T>` impl next to it. (They're written out rather than
    /// derived with a blanket impl so that, when a value is rejected, rustc reports the public `ProtobufValue` trait and
    /// its `on_unimplemented` notes instead of this one.) As this trait can't be named outside of this crate, neither
    /// trait can be implemented outside of it, and their methods can't be called.
    pub trait Encode<T: ?Sized>: super::ProtobufType {
        /// Writes the value, without a tag.
        fn write_value<W: Encoder>(writer: &mut W, value: &T) -> io::Result<()>;

        /// Writes the value as a complete field (tag and value).
        #[inline]
        fn write_field<W: Encoder>(writer: &mut W, field_number: u32, value: &T) -> io::Result<()> {
            writer.write_tag(tag(field_number, Self::wire_type()))?;
            Self::write_value(writer, value)
        }
    }
}

pub(crate) use private::Encode;

pub mod protobuf {
    //! Marker types describing how each Protocol Buffers scalar type is encoded.
    //!
    //! Each type in this module corresponds to one (or, for [`Varint`], several) Protocol Buffers scalar types, and
    //! implements [`ProtobufValue<T>`][super::ProtobufValue] for every Rust type `T` that can be written as that type
    //! without loss. These are the types that appear in the signatures of the builders for repeated and map fields, such
    //! as `RepeatedBuilder<'_, S, Varint<i64>>` for a `repeated int64` field.
    //!
    //! # Accepted values
    //!
    //! Every marker accepts both values and references to values, so both `add(x)` and `add(&x)` work, as do
    //! `add_many(vec)`, `add_many(&vec)`, and `add_many(vec.iter())`.
    //!
    //! Integer markers additionally accept narrower integer types, as long as the conversion is lossless (as defined by
    //! [`From`]): for example, an `int64` field accepts `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, and `u32`, while a `uint64`
    //! field accepts `u8`, `u16`, `u32`, and `u64`, but never a signed integer. Likewise, `float` accepts `f32` and any
    //! integer that `f32` can represent exactly (`i8`, `i16`, `u8`, `u16`), and `double` accepts `f32`, `f64`, and any
    //! integer that `f64` can represent exactly (up to `i32`/`u32`). The 64-bit integer markers also accept `usize`
    //! (unsigned) or `isize` (signed), which are at most 64 bits wide on every platform Rust supports, so values like
    //! `vec.len()` can be written without a cast.
    //!
    //! Enum markers accept a raw `i32` as well as the enum type itself, so that values without a variant in the
    //! generated enum (such as values of an open proto3 enum added after the code was generated) can still be written.
    //!
    //! | Protocol Buffers type | Marker          | Accepted Rust types (and references to them)          |
    //! |-----------------------|-----------------|-------------------------------------------------------|
    //! | `bool`                | `Varint<bool>`  | `bool`                                                |
    //! | `int32`               | `Varint<i32>`   | `i8`, `i16`, `i32`, `u8`, `u16`                       |
    //! | `int64`               | `Varint<i64>`   | `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32` |
    //! | `uint32`              | `Varint<u32>`   | `u8`, `u16`, `u32`                                    |
    //! | `uint64`              | `Varint<u64>`   | `u8`, `u16`, `u32`, `u64`, `usize`                    |
    //! | `sint32`              | `Sint32<i32>`   | `i8`, `i16`, `i32`, `u8`, `u16`                       |
    //! | `sint64`              | `Sint64<i64>`   | `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32` |
    //! | `fixed32`             | `Fixed32<u32>`  | `u8`, `u16`, `u32`                                    |
    //! | `fixed64`             | `Fixed64<u64>`  | `u8`, `u16`, `u32`, `u64`, `usize`                    |
    //! | `sfixed32`            | `Sfixed32<i32>` | `i8`, `i16`, `i32`, `u8`, `u16`                       |
    //! | `sfixed64`            | `Sfixed64<i64>` | `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32` |
    //! | `float`               | [`Float`]       | `f32`, `i8`, `i16`, `u8`, `u16`                       |
    //! | `double`              | [`Double`]      | `f32`, `f64`, `i8`, `i16`, `i32`, `u8`, `u16`, `u32`  |
    //! | enums                 | `Enum<E>`       | `E`, or a raw `i32` value                             |
    //! | `string`              | [`Str`]         | any `T: AsRef<str>`: `&str`, `String`, `Cow<str>`, …  |
    //! | `bytes`               | [`Bytes`]       | any `T: AsRef<[u8]>`: `&[u8]`, `Vec<u8>`, `[u8; N]`, … |
    //!
    //! `string` fields only accept UTF-8 text, so passing raw bytes to one is a compile-time error:
    //!
    //! ```compile_fail
    //! use piecemeal::types::{ProtobufValue, protobuf::Str};
    //!
    //! fn accepts<M: ProtobufValue<T>, T>(_: T) {}
    //!
    //! let raw: &[u8] = b"not necessarily UTF-8";
    //! accepts::<Str, _>(raw);
    //! ```
    //!
    //! Since every string is also a valid sequence of bytes, `bytes` fields accept strings as well as byte slices.
    //!
    //! # Example
    //!
    //! Markers are mostly useful for naming the builders of repeated and map fields, so that code writing them can be
    //! shared. This function can write any `repeated int64` field (here, `repeated int64 edit_timestamps = 16;` in the
    //! message `Post`), delta-encoding the values:
    //!
    //! ```
    //! # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
    //! use std::io;
    //!
    //! use piecemeal::types::protobuf::Varint;
    //! use piecemeal::{RepeatedBuilder, ScratchBuffer, ScratchWriter};
    //!
    //! fn add_deltas<S: ScratchBuffer>(
    //!     field: &mut RepeatedBuilder<'_, S, Varint<i64>>,
    //!     timestamps: &[i64],
    //! ) -> io::Result<()> {
    //!     let mut previous = 0;
    //!     field.add_many_mapped(timestamps, |&timestamp| {
    //!         let delta = timestamp - previous;
    //!         previous = timestamp;
    //!         delta
    //!     })
    //! }
    //!
    //! # #[cfg(feature = "__docs")] {
    //! use protos::blog::PostBuilder;
    //!
    //! let mut scratch = ScratchWriter::new(Vec::new());
    //! let mut post = PostBuilder::new(&mut scratch);
    //! post.edit_timestamps(|field| add_deltas(field, &[1000, 1001, 1003]))?;
    //!
    //! let mut output = Vec::new();
    //! post.finish(&mut output)?;
    //! assert_eq!(output, b"\x82\x01\x04\xe8\x07\x01\x02");
    //! # }
    //! # Ok::<(), io::Error>(())
    //! ```

    use std::marker::PhantomData;

    use super::{Encode, Enumeration, MapKey, ProtobufType, ProtobufValue, WireType};
    use crate::encoding::Encoder;

    /// Implements `ProtobufValue<T>` and `ProtobufValue<&T>` for `$marker`, for each `T` in the list, by converting
    /// the value to `$target` (losslessly, via `From`, or via the given conversion function) and writing it with
    /// `$write_fn`.
    macro_rules! impl_protobuf_values {
        ($marker:ty => $target:ty, $write_fn:ident, [$($from_ty:ty),+ $(,)?]) => {
            impl_protobuf_values!($marker => $target, $write_fn, <$target>::from, [$($from_ty),+]);
        };
        ($marker:ty => $target:ty, $write_fn:ident, $convert:expr, [$($from_ty:ty),+ $(,)?]) => {
            $(
                impl ProtobufValue<$from_ty> for $marker {}
                impl<'a> ProtobufValue<&'a $from_ty> for $marker {}

                impl Encode<$from_ty> for $marker {
                    #[inline]
                    fn write_value<W: Encoder>(writer: &mut W, value: &$from_ty) -> ::std::io::Result<()> {
                        writer.$write_fn(($convert)(*value))
                    }
                }

                impl<'a> Encode<&'a $from_ty> for $marker {
                    #[inline]
                    fn write_value<W: Encoder>(writer: &mut W, value: &&'a $from_ty) -> ::std::io::Result<()> {
                        writer.$write_fn(($convert)(**value))
                    }
                }
            )+
        };
    }

    /// Declares a marker type, with its wire type, and whether it can be packed and used as a map key.
    macro_rules! marker_type {
        ($(#[$meta:meta])* $name:ident $(<$param:ident>)?, $wire_type:ident, packable = $packable:expr, map_key = $map_key:tt) => {
            $(#[$meta])*
            pub struct $name $(<$param>)? {
                _bound: PhantomData<marker_type!(@param $($param)?)>,
            }

            impl $(<$param>)? ProtobufType for $name $(<$param>)? {
                fn wire_type() -> WireType {
                    WireType::$wire_type
                }

                fn packable() -> bool {
                    $packable
                }
            }

            impl $(<$param>)? super::private::Sealed for $name $(<$param>)? {}

            // Marker types are never constructed, but implement `Debug` (without requiring `T: Debug`) for completeness.
            impl $(<$param>)? ::std::fmt::Debug for $name $(<$param>)? {
                fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                    f.write_str(stringify!($name))
                }
            }

            marker_type!(@map_key $map_key, $name $(<$param>)?);
        };
        (@map_key true, $name:ident $(<$param:ident>)?) => {
            impl $(<$param>)? MapKey for $name $(<$param>)? {}
        };
        (@map_key false, $name:ident $(<$param:ident>)?) => {};
        (@param) => { () };
        (@param $param:ident) => { $param };
    }

    marker_type!(
        /// A variable-length encoded integer or boolean: `int32`, `int64`, `uint32`, `uint64`, or `bool`.
        ///
        /// The type parameter is the Rust type the value is encoded as (`i32`, `i64`, `u32`, `u64`, or `bool`). Values
        /// occupy between one and ten bytes on the wire; negative `int32` and `int64` values always occupy ten bytes.
        Varint<T>, Varint, packable = true, map_key = true
    );

    marker_type!(
        /// A zigzag-encoded, variable-length signed 32-bit integer: `sint32`.
        ///
        /// Values occupy between one and five bytes on the wire, with small negative values staying small.
        Sint32<T>, Varint, packable = true, map_key = true
    );

    marker_type!(
        /// A zigzag-encoded, variable-length signed 64-bit integer: `sint64`.
        ///
        /// Values occupy between one and ten bytes on the wire, with small negative values staying small.
        Sint64<T>, Varint, packable = true, map_key = true
    );

    marker_type!(
        /// A fixed-length unsigned 32-bit integer: `fixed32`.
        ///
        /// Values always occupy four bytes on the wire.
        Fixed32<T>, Fixed32, packable = true, map_key = true
    );

    marker_type!(
        /// A fixed-length unsigned 64-bit integer: `fixed64`.
        ///
        /// Values always occupy eight bytes on the wire.
        Fixed64<T>, Fixed64, packable = true, map_key = true
    );

    marker_type!(
        /// A fixed-length signed 32-bit integer: `sfixed32`.
        ///
        /// Values always occupy four bytes on the wire.
        Sfixed32<T>, Fixed32, packable = true, map_key = true
    );

    marker_type!(
        /// A fixed-length signed 64-bit integer: `sfixed64`.
        ///
        /// Values always occupy eight bytes on the wire.
        Sfixed64<T>, Fixed64, packable = true, map_key = true
    );

    marker_type!(
        /// A single-precision (32-bit) IEEE 754 floating-point number: `float`.
        ///
        /// Values always occupy four bytes on the wire.
        Float,
        Fixed32,
        packable = true,
        map_key = false
    );

    marker_type!(
        /// A double-precision (64-bit) IEEE 754 floating-point number: `double`.
        ///
        /// Values always occupy eight bytes on the wire.
        Double,
        Fixed64,
        packable = true,
        map_key = false
    );

    marker_type!(
        /// A Protocol Buffers enumeration.
        ///
        /// Values are encoded identically to `int32`: as a variable-length integer, with negative values
        /// sign-extended to ten bytes on the wire. Any type implementing [`Enumeration`] can be written through this
        /// field type, either by value or by reference.
        Enum<E>, Varint, packable = true, map_key = false
    );

    marker_type!(
        /// A length-delimited UTF-8 string: `string`.
        ///
        /// Accepts any value implementing [`AsRef<str>`], such as `&str`, `String`, `&String`, `Cow<str>`, `Box<str>`,
        /// or `Arc<str>`, and references to them. Byte slices are not accepted, as `string` fields must contain valid
        /// UTF-8; use a `bytes` field for arbitrary binary data.
        ///
        /// Named `Str` rather than `String` so it can't be confused with (or shadow) [`std::string::String`].
        Str,
        LengthDelimited,
        packable = false,
        map_key = true
    );

    marker_type!(
        /// A length-delimited sequence of arbitrary bytes: `bytes`.
        ///
        /// Accepts any value implementing [`AsRef<[u8]>`][AsRef], such as `&[u8]`, `Vec<u8>`, `&Vec<u8>`, `[u8; N]`,
        /// `&[u8; N]`, `Cow<[u8]>`, or `Box<[u8]>`, and references to them. As strings are valid byte sequences, this
        /// includes `&str` and `String` too.
        Bytes,
        LengthDelimited,
        packable = false,
        map_key = false
    );

    impl<E: Enumeration> ProtobufValue<E> for Enum<E> {}
    impl<E: Enumeration> Encode<E> for Enum<E> {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &E) -> ::std::io::Result<()> {
            writer.write_enum(value.value())
        }
    }

    impl<E: Enumeration> ProtobufValue<&E> for Enum<E> {}
    impl<'a, E: Enumeration> Encode<&'a E> for Enum<E> {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &&'a E) -> ::std::io::Result<()> {
            writer.write_enum(value.value())
        }
    }

    // Raw enum values, for values that have no variant in the generated enum (e.g. values of open proto3 enums that were
    // added after the code was generated, or that are forwarded from elsewhere).
    impl<E: Enumeration> ProtobufValue<i32> for Enum<E> {}
    impl<E: Enumeration> Encode<i32> for Enum<E> {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &i32) -> ::std::io::Result<()> {
            writer.write_enum(*value)
        }
    }

    impl<E: Enumeration> ProtobufValue<&i32> for Enum<E> {}
    impl<'a, E: Enumeration> Encode<&'a i32> for Enum<E> {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &&'a i32) -> ::std::io::Result<()> {
            writer.write_enum(**value)
        }
    }

    impl<T: AsRef<str> + ?Sized> ProtobufValue<T> for Str {}
    impl<T: AsRef<str> + ?Sized> Encode<T> for Str {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &T) -> ::std::io::Result<()> {
            writer.write_string(value.as_ref())
        }
    }

    impl<T: AsRef<[u8]> + ?Sized> ProtobufValue<T> for Bytes {}
    impl<T: AsRef<[u8]> + ?Sized> Encode<T> for Bytes {
        #[inline]
        fn write_value<W: Encoder>(writer: &mut W, value: &T) -> ::std::io::Result<()> {
            writer.write_bytes(value.as_ref())
        }
    }

    // Booleans.
    impl_protobuf_values!(Varint<bool> => bool, write_bool, [bool]);

    // Floating-point numbers, from any type that converts to them exactly.
    impl_protobuf_values!(Float => f32, write_float, [f32, i8, i16, u8, u16]);
    impl_protobuf_values!(Double => f64, write_double, [f32, f64, i8, i16, i32, u8, u16, u32]);

    // Variable-width integers. Narrower integers are accepted when they convert losslessly (signed fields accept
    // narrower unsigned integers, but unsigned fields never accept signed integers).
    impl_protobuf_values!(Varint<i32> => i32, write_int32, [i8, i16, i32, u8, u16]);
    impl_protobuf_values!(Varint<i64> => i64, write_int64, [i8, i16, i32, i64, u8, u16, u32]);
    impl_protobuf_values!(Varint<u32> => u32, write_uint32, [u8, u16, u32]);
    impl_protobuf_values!(Varint<u64> => u64, write_uint64, [u8, u16, u32, u64]);
    impl_protobuf_values!(Sint32<i32> => i32, write_sint32, [i8, i16, i32, u8, u16]);
    impl_protobuf_values!(Sint64<i64> => i64, write_sint64, [i8, i16, i32, i64, u8, u16, u32]);

    // Fixed-width integers.
    impl_protobuf_values!(Fixed32<u32> => u32, write_fixed32, [u8, u16, u32]);
    impl_protobuf_values!(Fixed64<u64> => u64, write_fixed64, [u8, u16, u32, u64]);
    impl_protobuf_values!(Sfixed32<i32> => i32, write_sfixed32, [i8, i16, i32, u8, u16]);
    impl_protobuf_values!(Sfixed64<i64> => i64, write_sfixed64, [i8, i16, i32, i64, u8, u16, u32]);

    // Pointer-sized integers, for the 64-bit markers only: `usize` and `isize` are at most 64 bits wide on every
    // platform Rust supports, so these conversions are lossless (which is checked at compile time below), but they may
    // be 64 bits wide, so they can't be written to 32-bit fields without loss.
    const _: () = assert!(usize::BITS <= 64 && isize::BITS <= 64);

    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    const fn usize_to_u64(value: usize) -> u64 {
        value as u64
    }

    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    const fn isize_to_i64(value: isize) -> i64 {
        value as i64
    }

    impl_protobuf_values!(Varint<u64> => u64, write_uint64, usize_to_u64, [usize]);
    impl_protobuf_values!(Fixed64<u64> => u64, write_fixed64, usize_to_u64, [usize]);
    impl_protobuf_values!(Varint<i64> => i64, write_int64, isize_to_i64, [isize]);
    impl_protobuf_values!(Sint64<i64> => i64, write_sint64, isize_to_i64, [isize]);
    impl_protobuf_values!(Sfixed64<i64> => i64, write_sfixed64, isize_to_i64, [isize]);
}

/// A Protocol Buffers wire type, as encoded in the low three bits of a field's tag.
///
/// See <https://protobuf.dev/programming-guides/encoding/#structure> for more information.
///
/// This enum is non-exhaustive: the deprecated group wire types (3 and 4) are not currently represented, as `piecemeal`
/// never writes them, but they may be added in the future.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WireType {
    /// Variable-width integer.
    ///
    /// Encodes integers using a variable number of bytes, depending on the magnitude of the value,
    /// consuming between one and ten bytes on the wire.
    ///
    /// See <https://protobuf.dev/programming-guides/encoding/#varints> for more information.
    Varint,

    /// Fixed 32-bit numerical value: (un)signed integer or single-precision floating point number.
    ///
    /// Consumes four bytes (32-bit) on the wire.
    Fixed32,

    /// Fixed 64-bit numerical value: (un)signed integer or double-precision floating point number.
    ///
    /// Consumes eight bytes (64-bit) on the wire.
    Fixed64,

    /// Length-delimiter field.
    ///
    /// Used for fields with variable length, such as strings, bytes, embedded messages, and packed
    /// repeated fields.
    LengthDelimited,
}

impl WireType {
    /// Gets the integer representation of the wire type.
    ///
    /// ```
    /// use piecemeal::types::WireType;
    ///
    /// assert_eq!(WireType::Varint.as_u32(), 0);
    /// assert_eq!(WireType::LengthDelimited.as_u32(), 2);
    /// ```
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            WireType::Varint => 0,
            WireType::Fixed64 => 1,
            WireType::LengthDelimited => 2,
            WireType::Fixed32 => 5,
        }
    }
}

/// A Protocol Buffers type.
///
/// This trait is implemented by the [marker types](protobuf) to describe how values of each type are encoded on the
/// wire. It is sealed: it can't be implemented outside of `piecemeal`.
///
/// ```
/// use piecemeal::types::{ProtobufType, WireType, protobuf::{Str, Varint}};
///
/// assert_eq!(Varint::<i64>::wire_type(), WireType::Varint);
/// assert!(Varint::<i64>::packable());
/// assert_eq!(Str::wire_type(), WireType::LengthDelimited);
/// assert!(!Str::packable());
/// ```
pub trait ProtobufType: private::Sealed {
    /// Returns the wire type for this type.
    fn wire_type() -> WireType;

    /// Returns `true` if this type can be packed.
    fn packable() -> bool {
        false
    }
}

/// A Protocol Buffers value.
///
/// `M: ProtobufValue<T>` means that a Rust value of type `T` can be written as the Protocol Buffers type described by
/// the [marker type][protobuf] `M`. It is used as a bound on builder methods, such as
/// [`RepeatedBuilder::add`](crate::RepeatedBuilder::add), to describe which values they accept; see the [`protobuf`]
/// module for the values each marker accepts.
///
/// # Sealed
///
/// This trait is sealed: it has no methods of its own, and is implemented exactly for the combinations of marker and
/// value type that `piecemeal` knows how to encode, so it can't be implemented outside of `piecemeal`. This lets
/// `piecemeal` accept more value types in future releases without breaking anyone. To write a custom type to a field,
/// convert it to one of the accepted types first.
///
/// ```compile_fail
/// use piecemeal::types::{ProtobufValue, protobuf::Varint};
///
/// struct Millis(u64);
///
/// impl ProtobufValue<Millis> for Varint<u64> {}
/// ```
#[diagnostic::on_unimplemented(
    message = "values of type `{T}` can't be written to this field (encoded as `{Self}`)",
    label = "`{T}` isn't accepted here",
    note = "fields accept the Rust types that convert to their Protocol Buffers type without loss, and references to them; \
            see the `piecemeal::types::protobuf` docs for the types each field accepts",
    note = "if this is an integer or float literal, add a suffix matching the field (e.g. `5u64` or `0.5f32`): \
            an unsuffixed literal can't pick between several accepted types, so it defaults to `i32` or `f64`"
)]
pub trait ProtobufValue<T: ?Sized>: Encode<T> {}

/// A Protocol Buffers enumeration type.
///
/// This trait is implemented by the code generated for every enum in a `.proto` file, and allows the enum
/// to be written in singular, repeated, and map fields via the [`Enum`][protobuf::Enum] field type.
///
/// Generated enums also implement `TryFrom<i32>` (failing with [`UnknownEnumValue`]), `From<Enum> for i32`, and
/// `Default` (the first value), and have `as_str_name` and `from_str_name` methods converting to and from the value
/// names in the `.proto` file.
///
/// # Example
///
/// Given the enum `PostStatus { DRAFT = 0; PUBLISHED = 1; ARCHIVED = 2; }`:
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use piecemeal::{Enumeration, UnknownEnumValue};
/// use protos::blog::PostStatus;
///
/// assert_eq!(PostStatus::PUBLISHED.value(), 1);
/// assert_eq!(PostStatus::try_from(2)?, PostStatus::ARCHIVED);
/// assert_eq!(PostStatus::try_from(7), Err(UnknownEnumValue(7)));
/// assert_eq!(PostStatus::from_str_name("DRAFT"), Some(PostStatus::DRAFT));
/// assert_eq!(PostStatus::default().as_str_name(), "DRAFT");
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
///
/// Enum fields accept the generated enum, or a raw `i32` (for values the generated enum doesn't have, such as values of
/// an open `proto3` enum added after the code was generated):
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> std::io::Result<()> {
/// use piecemeal::ScratchWriter;
/// use protos::blog::{PostBuilder, PostStatus};
///
/// let mut scratch = ScratchWriter::new(Vec::new());
/// let mut post = PostBuilder::new(&mut scratch);
/// post.status(PostStatus::PUBLISHED)?;
/// post.status(42)?;
///
/// let mut output = Vec::new();
/// post.finish(&mut output)?;
/// assert_eq!(output, [0x38, 0x01, 0x38, 42]);
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
///
/// It can also be implemented manually, for custom types that should be encoded as a Protocol Buffers enum:
///
/// ```
/// use piecemeal::Enumeration;
///
/// #[derive(Clone, Copy)]
/// struct HttpStatus(u16);
///
/// impl Enumeration for HttpStatus {
///     fn value(self) -> i32 {
///         i32::from(self.0)
///     }
/// }
///
/// assert_eq!(HttpStatus(404).value(), 404);
/// ```
pub trait Enumeration: Copy {
    /// Returns the numeric value of this enum variant, as it should be encoded on the wire.
    fn value(self) -> i32;
}

/// The error returned when converting an integer into a generated enum type fails.
///
/// Generated enums implement `TryFrom<i32>` with this error type: the conversion fails if the integer isn't the value of
/// any of the enum's variants. The unrecognized value is available as the tuple field.
///
/// ```
/// use piecemeal::types::UnknownEnumValue;
///
/// let err = UnknownEnumValue(42);
/// assert_eq!(err.0, 42);
/// assert_eq!(err.to_string(), "unknown enum value: 42");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnknownEnumValue(pub i32);

impl fmt::Display for UnknownEnumValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown enum value: {}", self.0)
    }
}

impl std::error::Error for UnknownEnumValue {}

/// A marker trait for the Protocol Buffers types that can be used as map keys.
///
/// In Protocol Buffers, map keys can be any integral or string type: that is, any scalar type besides floating-point
/// numbers, bytes, and enums. This trait is implemented by the corresponding [marker types][protobuf], and the map
/// builders accept any key value that the key's marker type accepts (e.g. `&str`, `String`, or `&String` for a `string`
/// key).
pub trait MapKey: ProtobufType {}

#[cfg(test)]
mod tests {
    use std::{borrow::Cow, rc::Rc, sync::Arc};

    use super::protobuf::{
        Bytes, Double, Enum, Fixed32, Fixed64, Float, Sfixed32, Sfixed64, Sint32, Sint64, Str,
        Varint,
    };
    use super::{Encode, Enumeration, MapKey, ProtobufType, ProtobufValue, WireType};

    #[derive(Clone, Copy)]
    enum Color {
        Red = 1,
        Negative = -1,
    }

    impl Enumeration for Color {
        fn value(self) -> i32 {
            self as i32
        }
    }

    #[test]
    fn test_enum_wire_type_and_packable() {
        assert!(matches!(
            <Enum<Color> as ProtobufType>::wire_type(),
            WireType::Varint
        ));
        assert!(<Enum<Color> as ProtobufType>::packable());
    }

    #[test]
    fn test_protobuf_value_enum() {
        let mut writer = Vec::new();
        <Enum<Color> as Encode<Color>>::write_value(&mut writer, &Color::Red).unwrap();
        assert_eq!(writer, [0x01]);
    }

    #[test]
    fn test_protobuf_value_ref_enum() {
        let mut writer = Vec::new();
        let c = &Color::Red;
        <Enum<Color> as Encode<&Color>>::write_value(&mut writer, &c).unwrap();
        assert_eq!(writer, [0x01]);
    }

    #[test]
    fn test_protobuf_value_negative_enum_is_sign_extended() {
        let mut writer = Vec::new();
        <Enum<Color> as Encode<Color>>::write_value(&mut writer, &Color::Negative).unwrap();
        // Negative enum values are encoded like int32: sign-extended to a ten-byte varint.
        assert_eq!(
            writer,
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]
        );
    }

    #[test]
    fn test_protobuf_value_enum_write_field() {
        let mut writer = Vec::new();
        <Enum<Color> as Encode<Color>>::write_field(&mut writer, 3, &Color::Red).unwrap();
        // Tag: field 3, wire type varint (0) => 0x18.
        assert_eq!(writer, [0x18, 0x01]);
    }

    /// Writes `value` with the marker `P`, returning the encoded bytes.
    fn encode<P: ProtobufValue<T>, T: ?Sized>(value: &T) -> Vec<u8> {
        let mut writer = Vec::new();
        P::write_value(&mut writer, value).unwrap();
        writer
    }

    #[test]
    fn test_wire_types_and_packable() {
        assert!(matches!(Float::wire_type(), WireType::Fixed32));
        assert!(matches!(Double::wire_type(), WireType::Fixed64));
        assert!(matches!(Str::wire_type(), WireType::LengthDelimited));
        assert!(matches!(Bytes::wire_type(), WireType::LengthDelimited));
        assert!(Float::packable() && Double::packable());
        assert!(!Str::packable() && !Bytes::packable());
    }

    #[test]
    fn test_str_accepts_utf8_types() {
        let expected = [0x05, b'h', b'e', b'l', b'l', b'o'];
        let owned = String::from("hello");
        let borrowed: &str = "hello";

        assert_eq!(encode::<Str, str>("hello"), expected);
        assert_eq!(encode::<Str, &str>(&borrowed), expected);
        assert_eq!(encode::<Str, &&str>(&&borrowed), expected);
        assert_eq!(encode::<Str, String>(&owned), expected);
        assert_eq!(encode::<Str, &String>(&&owned), expected);
        assert_eq!(
            encode::<Str, Cow<'_, str>>(&Cow::Borrowed("hello")),
            expected
        );
        assert_eq!(
            encode::<Str, Cow<'_, str>>(&Cow::Owned(owned.clone())),
            expected
        );
        assert_eq!(encode::<Str, Box<str>>(&Box::from("hello")), expected);
        assert_eq!(encode::<Str, Arc<str>>(&Arc::from("hello")), expected);
        assert_eq!(encode::<Str, Rc<str>>(&Rc::from("hello")), expected);
    }

    #[test]
    fn test_bytes_accepts_byte_types() {
        let expected = [0x03, 1, 2, 3];
        let vec = vec![1u8, 2, 3];
        let slice: &[u8] = &[1, 2, 3];
        let array = [1u8, 2, 3];

        assert_eq!(encode::<Bytes, [u8]>(slice), expected);
        assert_eq!(encode::<Bytes, &[u8]>(&slice), expected);
        assert_eq!(encode::<Bytes, Vec<u8>>(&vec), expected);
        assert_eq!(encode::<Bytes, &Vec<u8>>(&&vec), expected);
        assert_eq!(encode::<Bytes, [u8; 3]>(&array), expected);
        assert_eq!(encode::<Bytes, &[u8; 3]>(&&array), expected);
        assert_eq!(
            encode::<Bytes, Cow<'_, [u8]>>(&Cow::Borrowed(slice)),
            expected
        );
        assert_eq!(encode::<Bytes, Box<[u8]>>(&Box::from(slice)), expected);
        // Strings are valid byte sequences, too.
        assert_eq!(encode::<Bytes, str>("\x01\x02\x03"), expected);
    }

    #[test]
    fn test_float_and_double() {
        assert_eq!(encode::<Float, f32>(&1.5), 1.5f32.to_le_bytes());
        assert_eq!(encode::<Float, &f32>(&&1.5), 1.5f32.to_le_bytes());
        assert_eq!(encode::<Float, i16>(&-3), (-3.0f32).to_le_bytes());
        assert_eq!(encode::<Float, u16>(&u16::MAX), 65535.0f32.to_le_bytes());
        assert_eq!(encode::<Double, f64>(&1.5), 1.5f64.to_le_bytes());
        assert_eq!(encode::<Double, f32>(&1.5), 1.5f64.to_le_bytes());
        assert_eq!(
            encode::<Double, i32>(&i32::MIN),
            f64::from(i32::MIN).to_le_bytes()
        );
        assert_eq!(
            encode::<Double, &u32>(&&u32::MAX),
            f64::from(u32::MAX).to_le_bytes()
        );
    }

    #[test]
    fn test_integer_widening_is_value_preserving() {
        // int64 accepts narrower signed and unsigned integers.
        assert_eq!(
            encode::<Varint<i64>, u32>(&u32::MAX),
            encode::<Varint<i64>, i64>(&i64::from(u32::MAX))
        );
        assert_eq!(
            encode::<Varint<i64>, i8>(&-1),
            encode::<Varint<i64>, i64>(&-1)
        );
        // int32 accepts u8/u16.
        assert_eq!(encode::<Varint<i32>, u16>(&300), [0xAC, 0x02]);
        // uint64 accepts narrower unsigned integers.
        assert_eq!(encode::<Varint<u64>, u8>(&200), [0xC8, 0x01]);
        // sint64 zigzag-encodes after widening.
        assert_eq!(encode::<Sint64<i64>, i16>(&-1), [0x01]);
        assert_eq!(encode::<Sint64<i64>, u32>(&1), [0x02]);
        assert_eq!(encode::<Sint32<i32>, u8>(&1), [0x02]);
        // Fixed-width integers keep their width.
        assert_eq!(encode::<Fixed64<u64>, u16>(&1), 1u64.to_le_bytes());
        assert_eq!(encode::<Fixed32<u32>, u8>(&1), 1u32.to_le_bytes());
        assert_eq!(encode::<Sfixed64<i64>, u32>(&1), 1i64.to_le_bytes());
        assert_eq!(encode::<Sfixed32<i32>, i8>(&-1), (-1i32).to_le_bytes());
    }

    #[test]
    fn test_references_to_primitives() {
        assert_eq!(encode::<Varint<bool>, &bool>(&&true), [0x01]);
        assert_eq!(encode::<Varint<u32>, &u32>(&&150), [0x96, 0x01]);
        assert_eq!(encode::<Varint<i64>, &u32>(&&150), [0x96, 0x01]);
        assert_eq!(encode::<Sint32<i32>, &i32>(&&-1), [0x01]);
        assert_eq!(encode::<Fixed32<u32>, &u32>(&&1), 1u32.to_le_bytes());
    }

    #[test]
    fn test_pointer_sized_integers() {
        assert_eq!(encode::<Varint<u64>, usize>(&300), [0xAC, 0x02]);
        assert_eq!(encode::<Varint<u64>, &usize>(&&300), [0xAC, 0x02]);
        assert_eq!(
            encode::<Varint<u64>, usize>(&usize::MAX),
            encode::<Varint<u64>, u64>(&(usize::MAX as u64))
        );
        assert_eq!(encode::<Fixed64<u64>, usize>(&1), 1u64.to_le_bytes());
        assert_eq!(
            encode::<Varint<i64>, isize>(&-1),
            encode::<Varint<i64>, i64>(&-1)
        );
        assert_eq!(encode::<Sint64<i64>, &isize>(&&-1), [0x01]);
        assert_eq!(encode::<Sfixed64<i64>, isize>(&-2), (-2i64).to_le_bytes());

        // `len()` can be written directly to `uint64` fields.
        let lens: Vec<usize> = vec![1, 2];
        let mut writer = Vec::new();
        for len in &lens {
            <Varint<u64> as Encode<&usize>>::write_value(&mut writer, &len).unwrap();
        }
        assert_eq!(writer, [0x01, 0x02]);
    }

    #[test]
    fn test_enum_accepts_raw_values() {
        // Values without a variant (e.g. of an open proto3 enum) can be written as raw `i32`s.
        assert_eq!(encode::<Enum<Color>, i32>(&5), [0x05]);
        assert_eq!(
            encode::<Enum<Color>, &i32>(&&1),
            encode::<Enum<Color>, Color>(&Color::Red)
        );
        assert_eq!(
            encode::<Enum<Color>, i32>(&-1),
            encode::<Enum<Color>, Color>(&Color::Negative)
        );
    }

    #[test]
    fn test_enum_integer_literals_infer_as_raw_values() {
        // An integer literal has exactly one candidate (`i32`), so it doesn't need annotating.
        fn encode_inferred<T>(value: T) -> Vec<u8>
        where
            Enum<Color>: ProtobufValue<T>,
        {
            encode::<Enum<Color>, T>(&value)
        }
        assert_eq!(encode_inferred(7), [0x07]);
        assert_eq!(encode_inferred(Color::Red), [0x01]);
    }

    #[test]
    fn test_map_key_markers() {
        fn assert_map_key<K: MapKey>() {}
        assert_map_key::<Varint<bool>>();
        assert_map_key::<Varint<i32>>();
        assert_map_key::<Varint<u64>>();
        assert_map_key::<Sint32<i32>>();
        assert_map_key::<Sint64<i64>>();
        assert_map_key::<Fixed32<u32>>();
        assert_map_key::<Fixed64<u64>>();
        assert_map_key::<Sfixed32<i32>>();
        assert_map_key::<Sfixed64<i64>>();
        assert_map_key::<Str>();
    }
}
