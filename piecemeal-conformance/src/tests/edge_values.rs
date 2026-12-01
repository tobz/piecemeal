//! Byte-exact conformance tests for edge values.
//!
//! Wherever `piecemeal` and `prost` both produce the canonical encoding of a message -- fields written in field-number
//! order, packed fields in a single record, map entries in key order (the `prost` structs for these packages use
//! `BTreeMap`s) -- these tests assert that the encoded bytes are identical to `prost`'s `encode_to_vec`.
//!
//! The one intentional difference is that `piecemeal` writes every field it is given, including proto3 fields
//! explicitly set to their default value (and map entry keys and values equal to their defaults), while `prost` elides
//! them. Where that applies, the tests instead assert that the output decodes to the expected message.

use std::fmt::Debug;
use std::io;

use piecemeal::ScratchWriter;
use prost::Message;

use crate::prost_protos::edge_values as pb;
use crate::prost_protos::edge_values_proto2 as pb2;
use crate::protos::edge_values as pm;
use crate::protos::edge_values_proto2 as pm2;

/// Builds a message with a fresh scratch writer, populating it with `$body` (in which `?` may be used), and returns its
/// encoding.
macro_rules! encode {
    ($builder:ty, |$b:ident| $body:block) => {{
        let mut scratch = ScratchWriter::new(Vec::new());
        let mut $b = <$builder>::new(&mut scratch);
        let result: io::Result<()> = (|| {
            $body;
            Ok(())
        })();
        result.unwrap();
        let mut out = Vec::new();
        $b.finish(&mut out).unwrap();
        out
    }};
}

/// Asserts that `actual` is the canonical encoding of the single-field message `expected`.
///
/// If `prost` elides the field (because it holds the proto3 default value), `actual` must still contain the
/// explicitly-set field, and decode to `expected`.
#[track_caller]
fn assert_single_field<M: Message + Default + PartialEq + Debug>(actual: &[u8], expected: &M) {
    let canonical = expected.encode_to_vec();
    if canonical.is_empty() {
        assert!(
            !actual.is_empty(),
            "explicitly-set default should be written: {expected:?}"
        );
        assert_eq!(M::decode(actual).unwrap(), *expected);
    } else {
        assert_eq!(actual, canonical, "encoding of {expected:?}");
    }
}

/// Returns the number of bytes in the varint encoding of `v`.
fn varint_len(v: u64) -> usize {
    (64 - (v | 1).leading_zeros() as usize).div_ceil(7)
}

/// Checks every value of a scalar field of `Scalars`, each in its own message, against `prost`.
macro_rules! check_scalar {
    ($field:ident, [$($v:expr),+ $(,)?]) => {
        for v in [$($v),+] {
            let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
                b.$field(v)?;
            });
            let expected = pb::Scalars {
                $field: v.into(),
                ..Default::default()
            };
            assert_single_field(&actual, &expected);
        }
    };
}

#[test]
fn integer_scalars_at_limits() {
    check_scalar!(int32_field, [0, 1, -1, 127, 128, -128, i32::MIN, i32::MAX]);
    check_scalar!(
        int64_field,
        [0, 1, -1, 127, 128, i64::from(i32::MIN), i64::MIN, i64::MAX]
    );
    check_scalar!(uint32_field, [0, 1, 127, 128, 16383, 16384, u32::MAX]);
    check_scalar!(
        uint64_field,
        [0, 1, 127, 128, (1 << 56) - 1, 1 << 56, 1 << 63, u64::MAX]
    );
    check_scalar!(
        sint32_field,
        [0, 1, -1, 63, -64, 64, -65, i32::MIN, i32::MAX]
    );
    check_scalar!(
        sint64_field,
        [0, 1, -1, 63, -64, 64, -65, i64::MIN, i64::MAX]
    );
    check_scalar!(fixed32_field, [0, 1, u32::MAX]);
    check_scalar!(fixed64_field, [0, 1, u64::MAX]);
    check_scalar!(sfixed32_field, [0, 1, -1, i32::MIN, i32::MAX]);
    check_scalar!(sfixed64_field, [0, 1, -1, i64::MIN, i64::MAX]);
    check_scalar!(bool_field, [false, true]);
}

#[test]
fn negative_int32_is_sign_extended_to_ten_bytes() {
    let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.int32_field(-1)?;
    });
    assert_eq!(
        actual,
        [
            0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01
        ]
    );

    // Likewise for negative enum values.
    let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.enum_field(pm::Level::MIN)?;
    });
    assert_eq!(actual.len(), 2 + 10);
    assert_eq!(
        actual,
        pb::Scalars {
            enum_field: i32::MIN,
            ..Default::default()
        }
        .encode_to_vec()
    );
}

#[test]
fn float_scalars_at_limits() {
    check_scalar!(
        float_field,
        [
            0.0f32,
            1.0,
            -1.0,
            f32::MIN,
            f32::MAX,
            f32::MIN_POSITIVE,
            f32::EPSILON,
            // Smallest and largest subnormals.
            f32::from_bits(1),
            f32::from_bits(0x007f_ffff),
            -f32::from_bits(1),
            f32::INFINITY,
            f32::NEG_INFINITY,
        ]
    );
    check_scalar!(
        double_field,
        [
            0.0f64,
            1.0,
            -1.0,
            f64::MIN,
            f64::MAX,
            f64::MIN_POSITIVE,
            f64::EPSILON,
            f64::from_bits(1),
            f64::from_bits(0x000f_ffff_ffff_ffff),
            -f64::from_bits(1),
            f64::INFINITY,
            f64::NEG_INFINITY,
        ]
    );
}

#[test]
fn float_nans_preserve_their_bits() {
    // NaNs aren't equal to themselves, so compare the encoding, and the bits of the decoded value.
    for bits in [
        0x7fc0_0000u32,
        0xffc0_0000,
        0x7f80_0001,
        0x7fc0_0001,
        0xffff_ffff,
    ] {
        let v = f32::from_bits(bits);
        let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
            b.float_field(v)?;
        });
        let mut expected = vec![0x65];
        expected.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(actual, expected);
        let canonical = pb::Scalars {
            float_field: v,
            ..Default::default()
        }
        .encode_to_vec();
        assert_eq!(actual, canonical);
        let decoded = pb::Scalars::decode(actual.as_slice()).unwrap();
        assert_eq!(decoded.float_field.to_bits(), bits);
    }

    for bits in [
        0x7ff8_0000_0000_0000u64,
        0xfff8_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        0x7ff8_0000_dead_beef,
        0xffff_ffff_ffff_ffff,
    ] {
        let v = f64::from_bits(bits);
        let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
            b.double_field(v)?;
        });
        let mut expected = vec![0x69];
        expected.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(actual, expected);
        let canonical = pb::Scalars {
            double_field: v,
            ..Default::default()
        }
        .encode_to_vec();
        assert_eq!(actual, canonical);
        let decoded = pb::Scalars::decode(actual.as_slice()).unwrap();
        assert_eq!(decoded.double_field.to_bits(), bits);
    }
}

#[test]
fn negative_zero_is_written() {
    // `-0.0 == 0.0`, so `prost` elides it as a proto3 default, but `piecemeal` writes it (as the reference
    // implementation does, since it compares bit patterns): the sign must survive decoding.
    let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.float_field(-0.0f32)?.double_field(-0.0f64)?;
    });
    assert_eq!(
        actual,
        [
            0x65, 0x00, 0x00, 0x00, 0x80, // float
            0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, // double
        ]
    );
    let decoded = pb::Scalars::decode(actual.as_slice()).unwrap();
    assert_eq!(decoded.float_field.to_bits(), (-0.0f32).to_bits());
    assert_eq!(decoded.double_field.to_bits(), (-0.0f64).to_bits());
}

#[test]
fn strings_and_bytes() {
    check_scalar!(
        string_field,
        [
            "",
            "a",
            "\0",
            "héllo wörld",
            "日本語のテキスト",
            "🦀 emoji 👩‍👩‍👧",
            "\u{10ffff}\u{fffd}\u{feff}",
        ]
    );
    let all_bytes: Vec<u8> = (0..=255).collect();
    check_scalar!(
        bytes_field,
        [&[][..], &[0][..], &[0xff, 0xfe, 0x80][..], &all_bytes[..]]
    );

    // Owned and borrowed string types all encode the same.
    let s = String::from("ünïcödé");
    let from_string = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.string_field(&s)?;
    });
    let from_box = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.string_field(Box::<str>::from(s.as_str()))?;
    });
    assert_eq!(from_string, from_box);
}

#[test]
fn enums_including_unknown_values() {
    use pm::Level;

    check_scalar!(
        enum_field,
        [
            Level::LEVEL_UNSPECIFIED,
            Level::LOW,
            Level::HIGH,
            Level::NEGATIVE,
            Level::MIN,
            Level::MAX
        ]
    );
    // Raw values, including ones with no variant (as in an open proto3 enum).
    check_scalar!(
        enum_field,
        [0i32, 1, 2, -2, 12345, i32::MIN + 1, i32::MAX - 1]
    );
}

#[test]
fn all_scalars_in_one_message() {
    for (int, uint) in [
        (1i64, 1u64),
        (-1, u64::MAX),
        (i64::MIN, 1 << 63),
        (i64::MAX, 128),
    ] {
        // Every field is non-default, so `prost` writes them all, in field-number order.
        let i32v = i32::try_from(int.clamp(i32::MIN.into(), i32::MAX.into())).unwrap();
        let u32v = u32::try_from(uint.min(u32::MAX.into())).unwrap();
        let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
            b.int32_field(i32v)?
                .int64_field(int)?
                .uint32_field(u32v)?
                .uint64_field(uint)?
                .sint32_field(i32v)?
                .sint64_field(int)?
                .bool_field(true)?
                .fixed32_field(u32v)?
                .fixed64_field(uint)?
                .sfixed32_field(i32v)?
                .sfixed64_field(int)?
                .float_field(f32::MIN_POSITIVE)?
                .double_field(f64::MAX)?
                .string_field("ß")?
                .bytes_field([0u8])?
                .enum_field(pm::Level::NEGATIVE)?;
        });
        let expected = pb::Scalars {
            int32_field: i32v,
            int64_field: int,
            uint32_field: u32v,
            uint64_field: uint,
            sint32_field: i32v,
            sint64_field: int,
            bool_field: true,
            fixed32_field: u32v,
            fixed64_field: uint,
            sfixed32_field: i32v,
            sfixed64_field: int,
            float_field: f32::MIN_POSITIVE,
            double_field: f64::MAX,
            string_field: "ß".into(),
            bytes_field: vec![0],
            enum_field: -1,
        };
        assert_eq!(actual, expected.encode_to_vec());
    }
}

#[test]
fn explicitly_set_proto3_defaults_are_written() {
    let actual = encode!(pm::ScalarsBuilder<'_, Vec<u8>>, |b| {
        b.int32_field(0)?
            .int64_field(0)?
            .uint32_field(0u32)?
            .uint64_field(0u64)?
            .sint32_field(0)?
            .sint64_field(0)?
            .bool_field(false)?
            .fixed32_field(0u32)?
            .fixed64_field(0u64)?
            .sfixed32_field(0)?
            .sfixed64_field(0)?
            .float_field(0.0f32)?
            .double_field(0.0)?
            .string_field("")?
            .bytes_field([])?
            .enum_field(pm::Level::LEVEL_UNSPECIFIED)?;
    });
    #[rustfmt::skip]
    let expected = [
        0x08, 0x00, 0x10, 0x00, 0x18, 0x00, 0x20, 0x00, 0x28, 0x00, 0x30, 0x00, 0x38, 0x00,
        0x45, 0, 0, 0, 0,
        0x49, 0, 0, 0, 0, 0, 0, 0, 0,
        0x55, 0, 0, 0, 0,
        0x59, 0, 0, 0, 0, 0, 0, 0, 0,
        0x65, 0, 0, 0, 0,
        0x69, 0, 0, 0, 0, 0, 0, 0, 0,
        0x72, 0x00, 0x7a, 0x00,
        0x80, 0x01, 0x00,
    ];
    assert_eq!(actual, expected);
    assert_eq!(
        pb::Scalars::decode(actual.as_slice()).unwrap(),
        pb::Scalars::default()
    );
}

#[test]
fn multi_byte_tags() {
    // Field numbers at each boundary where the tag (`number << 3 | wire_type`) needs another varint byte.
    let actual = encode!(pm::TagsBuilder<'_, Vec<u8>>, |b| {
        b.f1(1)?
            .f15(1)?
            .f16(1)?
            .f2047(1)?
            .f2048(1)?
            .f262143(1)?
            .f262144(1)?
            .f33554431(1)?
            .f33554432(1)?
            .f536870911("max")?;
    });
    let expected = pb::Tags {
        f1: 1,
        f15: 1,
        f16: 1,
        f2047: 1,
        f2048: 1,
        f262143: 1,
        f262144: 1,
        f33554431: 1,
        f33554432: 1,
        f536870911: "max".into(),
        ..Default::default()
    };
    assert_eq!(actual, expected.encode_to_vec());

    // Tag sizes 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, plus one byte per `int32` value, plus 1 + 3 for the string.
    assert_eq!(
        actual.len(),
        (1 + 1 + 2 + 2 + 3 + 3 + 4 + 4 + 5) + 9 + 5 + 4
    );
    assert!(actual.ends_with(&[0xfa, 0xff, 0xff, 0xff, 0x0f, 0x03, b'm', b'a', b'x']));

    // Each tag on its own.
    for (n, len) in [
        (1u32, 1usize),
        (15, 1),
        (16, 2),
        (2047, 2),
        (2048, 3),
        (262_143, 3),
        (262_144, 4),
        (33_554_431, 4),
        (33_554_432, 5),
    ] {
        let actual = encode!(pm::TagsBuilder<'_, Vec<u8>>, |b| {
            match n {
                1 => b.f1(-1)?,
                15 => b.f15(-1)?,
                16 => b.f16(-1)?,
                2047 => b.f2047(-1)?,
                2048 => b.f2048(-1)?,
                262_143 => b.f262143(-1)?,
                262_144 => b.f262144(-1)?,
                33_554_431 => b.f33554431(-1)?,
                _ => b.f33554432(-1)?,
            };
        });
        assert_eq!(actual.len(), len + 10, "field {n}");
        assert_eq!(
            pb::Tags::decode(actual.as_slice()).unwrap().encode_to_vec(),
            actual
        );
    }
}

#[test]
fn length_delimited_fields_at_max_field_numbers() {
    let actual = encode!(pm::TagsBuilder<'_, Vec<u8>>, |b| {
        b.blob_536870909(|blob| {
            blob.data([0xee; 128])?;
            Ok(())
        })?
        .packed_536870910(|rb| {
            rb.add(i32::MIN)?;
            rb.add_many([-1, 0, 1, i32::MAX])
        })?
        .f536870911("")?;
    });
    let expected = pb::Tags {
        blob_536870909: Some(pb::Blob {
            data: vec![0xee; 128],
        }),
        packed_536870910: vec![i32::MIN, -1, 0, 1, i32::MAX],
        ..Default::default()
    };
    // `piecemeal` writes the explicitly-set empty string; `prost` elides it.
    let suffix = [0xfa, 0xff, 0xff, 0xff, 0x0f, 0x00];
    assert!(actual.ends_with(&suffix));
    assert_eq!(
        actual[..actual.len() - suffix.len()],
        expected.encode_to_vec()
    );
    assert_eq!(pb::Tags::decode(actual.as_slice()).unwrap(), expected);
}

/// Returns the length of a `bytes` field 1 such that the enclosing `Blob` message is exactly `size` bytes.
fn data_len_for_blob_size(size: usize) -> Option<usize> {
    (1..=5).find_map(|prefix| {
        let len = size.checked_sub(1 + prefix)?;
        (varint_len(len as u64) == prefix).then_some(len)
    })
}

#[test]
fn length_prefix_boundaries() {
    for size in [
        0usize, 3, 127, 128, 129, 16_383, 16_384, 16_385, 2_097_151, 2_097_152, 2_097_153,
    ] {
        // A nested message of exactly `size` bytes.
        let data = match size {
            0 => None,
            _ => Some(vec![0xa5u8; data_len_for_blob_size(size).unwrap()]),
        };
        let actual = encode!(pm::BlobHolderBuilder<'_, Vec<u8>>, |b| {
            b.blob(|blob| {
                if let Some(data) = &data {
                    blob.data(data)?;
                }
                Ok(())
            })?;
        });
        let expected = pb::BlobHolder {
            blob: Some(pb::Blob {
                data: data.clone().unwrap_or_default(),
            }),
            raw: Vec::new(),
        };
        assert_eq!(expected.blob.as_ref().unwrap().encoded_len(), size);
        assert_eq!(
            actual,
            expected.encode_to_vec(),
            "nested message of {size} bytes"
        );
        assert_eq!(actual.len(), 1 + varint_len(size as u64) + size);

        // A `bytes` field of exactly `size` bytes, after the nested message. (Size zero is skipped, as `prost` elides
        // empty `bytes` fields.)
        if size == 0 {
            continue;
        }
        let raw = vec![0x5au8; size];
        let actual = encode!(pm::BlobHolderBuilder<'_, Vec<u8>>, |b| {
            b.blob(|blob| {
                blob.data(&raw)?;
                Ok(())
            })?
            .raw(&raw)?;
        });
        let expected = pb::BlobHolder {
            blob: Some(pb::Blob { data: raw.clone() }),
            raw: raw.clone(),
        };
        assert_eq!(
            actual,
            expected.encode_to_vec(),
            "bytes field of {size} bytes"
        );

        // A top-level message of exactly `size` bytes, written length-delimited.
        {
            let data = vec![0u8; data_len_for_blob_size(size).unwrap()];
            let mut scratch = ScratchWriter::new(Vec::new());
            let mut b = pm::BlobBuilder::new(&mut scratch);
            b.data(&data).unwrap();
            let mut actual = Vec::new();
            b.finish_length_delimited(&mut actual).unwrap();
            let expected = pb::Blob { data };
            assert_eq!(actual, expected.encode_length_delimited_to_vec());
            assert_eq!(actual.len(), varint_len(size as u64) + size);
        }
    }
}

fn nest_piecemeal(
    b: &mut pm::RecursiveBuilder<'_, Vec<u8>>,
    level: i32,
    depth: i32,
) -> io::Result<()> {
    if level < depth {
        b.child(|child| nest_piecemeal(child, level + 1, depth))?;
    }
    // A large `depth` value makes each level several bytes long, so the outer levels' lengths need multi-byte varints.
    b.depth(level * 1_000_000)?;
    Ok(())
}

fn nest_prost(level: i32, depth: i32) -> pb::Recursive {
    pb::Recursive {
        child: (level < depth).then(|| Box::new(nest_prost(level + 1, depth))),
        depth: level * 1_000_000,
    }
}

#[test]
fn deep_nesting() {
    for depth in [1, 2, 63, 64, 65, 200] {
        let actual = encode!(pm::RecursiveBuilder<'_, Vec<u8>>, |b| {
            nest_piecemeal(&mut b, 1, depth)?;
        });
        let expected = nest_prost(1, depth);
        assert_eq!(actual, expected.encode_to_vec(), "depth {depth}");
        // `prost` refuses to decode messages nested more than 100 levels deep.
        if depth <= 64 {
            assert_eq!(pb::Recursive::decode(actual.as_slice()).unwrap(), expected);
        }

        let mut scratch = ScratchWriter::new(Vec::new());
        let mut b = pm::RecursiveBuilder::new(&mut scratch);
        nest_piecemeal(&mut b, 1, depth).unwrap();
        let mut actual = Vec::new();
        b.finish_length_delimited(&mut actual).unwrap();
        assert_eq!(
            actual,
            expected.encode_length_delimited_to_vec(),
            "depth {depth}, length-delimited"
        );
    }
}

#[test]
fn packed_repeated_every_type() {
    use pm::Level;

    let actual = encode!(pm::PackedBuilder<'_, Vec<u8>>, |b| {
        b.int32_values(|rb| {
            rb.add(0)?;
            rb.add_many([1, -1, i32::MIN])?;
            rb.add(i32::MAX)?;
            rb.add_many_mapped([127u8, 128], i32::from)
        })?
        .int64_values(|rb| {
            rb.add_many([i64::MIN, -1])?;
            rb.add(0)?;
            rb.add_many([i64::MAX].iter())
        })?
        .uint32_values(|rb| {
            rb.add(u32::MAX)?;
            rb.add_many([0u32, 16_384])
        })?
        .uint64_values(|rb| {
            rb.add_many([u64::MAX, 0, 1 << 63])?;
            rb.add(1u64)
        })?
        .sint32_values(|rb| {
            rb.add_many([i32::MIN, i32::MAX])?;
            rb.add_many([0, -1, 1])
        })?
        .sint64_values(|rb| {
            rb.add(i64::MIN)?;
            rb.add(i64::MAX)?;
            rb.add_many([0i64, -64, 64])
        })?
        .bool_values(|rb| {
            rb.add(false)?;
            rb.add_many([true, false])
        })?
        .fixed32_values(|rb| {
            rb.add_many([0u32, u32::MAX])?;
            rb.add(1u32)
        })?
        .fixed64_values(|rb| {
            rb.add(u64::MAX)?;
            rb.add_many([0u64, 1])
        })?
        .sfixed32_values(|rb| {
            rb.add_many([i32::MIN, -1])?;
            rb.add_many([0, i32::MAX])
        })?
        .sfixed64_values(|rb| {
            rb.add(i64::MIN)?;
            rb.add_many([0i64, i64::MAX])
        })?
        .float_values(|rb| {
            rb.add_many([0.0f32, -0.0, f32::INFINITY])?;
            rb.add(f32::from_bits(1))?;
            rb.add_many([f32::NEG_INFINITY, f32::MAX])
        })?
        .double_values(|rb| {
            rb.add(-0.0f64)?;
            rb.add_many([f64::MIN, f64::from_bits(1), f64::NEG_INFINITY])
        })?
        .enum_values(|rb| {
            rb.add(Level::LEVEL_UNSPECIFIED)?;
            rb.add_many([Level::HIGH, Level::NEGATIVE])?;
            rb.add_many([Level::MIN, Level::MAX].iter())?;
            // Raw values, including one with no variant.
            rb.add(12345)?;
            rb.add_many([1i32, -2])
        })?
        .string_values(|rb| {
            rb.add("")?;
            rb.add_many(["ü", "🦀"])
        })?
        .bytes_values(|rb| {
            rb.add([])?;
            rb.add_many([&[0u8][..], &[0xff; 200][..]])
        })?
        .add_message_values(|_| Ok(()))?
        .add_message_values(|m| {
            m.data([1, 2, 3])?;
            Ok(())
        })?
        .add_message_values(|m| {
            m.data([0])?;
            Ok(())
        })?;
    });
    let expected = pb::Packed {
        int32_values: vec![0, 1, -1, i32::MIN, i32::MAX, 127, 128],
        int64_values: vec![i64::MIN, -1, 0, i64::MAX],
        uint32_values: vec![u32::MAX, 0, 16_384],
        uint64_values: vec![u64::MAX, 0, 1 << 63, 1],
        sint32_values: vec![i32::MIN, i32::MAX, 0, -1, 1],
        sint64_values: vec![i64::MIN, i64::MAX, 0, -64, 64],
        bool_values: vec![false, true, false],
        fixed32_values: vec![0, u32::MAX, 1],
        fixed64_values: vec![u64::MAX, 0, 1],
        sfixed32_values: vec![i32::MIN, -1, 0, i32::MAX],
        sfixed64_values: vec![i64::MIN, 0, i64::MAX],
        float_values: vec![
            0.0,
            -0.0,
            f32::INFINITY,
            f32::from_bits(1),
            f32::NEG_INFINITY,
            f32::MAX,
        ],
        double_values: vec![-0.0, f64::MIN, f64::from_bits(1), f64::NEG_INFINITY],
        enum_values: vec![0, 300, -1, i32::MIN, i32::MAX, 12345, 1, -2],
        string_values: vec!["".into(), "ü".into(), "🦀".into()],
        bytes_values: vec![vec![], vec![0], vec![0xff; 200]],
        message_values: vec![
            pb::Blob::default(),
            pb::Blob {
                data: vec![1, 2, 3],
            },
            pb::Blob { data: vec![0] },
        ],
        nested: None,
    };
    assert_eq!(actual, expected.encode_to_vec());
}

#[test]
fn packed_record_length_boundaries() {
    // A packed record whose contents are exactly 127, 128, 16383, or 16384 bytes long.
    for len in [127usize, 128, 16_383, 16_384] {
        let values = vec![1i32; len];
        let actual = encode!(pm::PackedBuilder<'_, Vec<u8>>, |b| {
            b.int32_values(|rb| {
                let (first, rest) = values.split_at(len / 2);
                rb.add_many(first)?;
                rb.add_many(rest)
            })?;
        });
        let expected = pb::Packed {
            int32_values: values.clone(),
            ..Default::default()
        };
        assert_eq!(actual, expected.encode_to_vec(), "{len} packed bytes");
        assert_eq!(actual.len(), 1 + varint_len(len as u64) + len);
    }
}

#[test]
fn packed_records_in_nested_messages() {
    // Packed records at the one- and two-byte length boundaries, inside nested messages whose own lengths cross the
    // same boundaries.
    for (outer, inner) in [
        (1usize, 126usize),
        (1, 127),
        (126, 1),
        (127, 1),
        (16_380, 127),
        (16_383, 16_383),
    ] {
        let outer_values = vec![-1i64; outer.div_ceil(10)];
        let inner_values = vec![0x7fu32; inner];
        let actual = encode!(pm::PackedBuilder<'_, Vec<u8>>, |b| {
            b.int64_values(|rb| rb.add_many(&outer_values))?
                .nested(|n| {
                    n.uint32_values(|rb| rb.add_many(&inner_values))?
                        .enum_values(|rb| rb.add_many_mapped(&outer_values, |v| *v as i32))?
                        .nested(|nn| {
                            nn.fixed32_values(|rb| rb.add_many(&inner_values))?;
                            Ok(())
                        })?;
                    Ok(())
                })?;
        });
        let expected = pb::Packed {
            int64_values: outer_values.clone(),
            nested: Some(Box::new(pb::Packed {
                uint32_values: inner_values.clone(),
                nested: Some(Box::new(pb::Packed {
                    fixed32_values: inner_values.clone(),
                    ..Default::default()
                })),
                enum_values: vec![-1; outer_values.len()],
                ..Default::default()
            })),
            ..Default::default()
        };
        assert_eq!(
            actual,
            expected.encode_to_vec(),
            "outer {outer}, inner {inner}"
        );

        // And the same message, length-delimited.
        let mut scratch = ScratchWriter::new(Vec::new());
        let mut b = pm::PackedBuilder::new(&mut scratch);
        b.int64_values(|rb| rb.add_many(&outer_values))
            .unwrap()
            .nested(|n| {
                n.uint32_values(|rb| rb.add_many(&inner_values))?
                    .enum_values(|rb| rb.add_many_mapped(&outer_values, |v| *v as i32))?
                    .nested(|nn| {
                        nn.fixed32_values(|rb| rb.add_many(&inner_values))?;
                        Ok(())
                    })?;
                Ok(())
            })
            .unwrap();
        let mut actual = Vec::new();
        b.finish_length_delimited(&mut actual).unwrap();
        assert_eq!(actual, expected.encode_length_delimited_to_vec());
    }
}

#[test]
fn empty_repeated_fields_are_omitted() {
    let actual = encode!(pm::PackedBuilder<'_, Vec<u8>>, |b| {
        b.int32_values(|_| Ok(()))?
            .int64_values(|rb| rb.add_many(Vec::<i64>::new()))?
            .bool_values(|rb| rb.add_many(std::iter::empty::<bool>()))?
            .double_values(|rb| rb.add_many_mapped(Vec::<u8>::new(), f64::from))?
            .enum_values(|rb| rb.add_many(Vec::<pm::Level>::new()))?
            .string_values(|rb| rb.add_many(Vec::<&str>::new()))?
            .bytes_values(|_| Ok(()))?;
    });
    assert!(actual.is_empty());

    let actual = encode!(pm::UnpackedBuilder<'_, Vec<u8>>, |b| {
        b.int32_values(|_| Ok(()))?
            .float_values(|rb| rb.add_many(Vec::<f32>::new()))?
            .enum_values(|_| Ok(()))?;
    });
    assert!(actual.is_empty());
}

#[test]
fn unpacked_repeated_every_type() {
    use pm::Level;

    let actual = encode!(pm::UnpackedBuilder<'_, Vec<u8>>, |b| {
        b.int32_values(|rb| {
            rb.add(0)?;
            rb.add_many([-1, i32::MIN, i32::MAX])
        })?
        .int64_values(|rb| rb.add_many([i64::MIN, 0, i64::MAX]))?
        .uint32_values(|rb| {
            rb.add(0u32)?;
            rb.add(u32::MAX)
        })?
        .uint64_values(|rb| rb.add_many([0u64, u64::MAX]))?
        .sint32_values(|rb| rb.add_many([i32::MIN, 0, i32::MAX]))?
        .sint64_values(|rb| rb.add_many([i64::MIN, 0, i64::MAX]))?
        .bool_values(|rb| rb.add_many([true, false]))?
        .fixed32_values(|rb| rb.add_many([0u32, u32::MAX]))?
        .fixed64_values(|rb| rb.add_many([0u64, u64::MAX]))?
        .sfixed32_values(|rb| rb.add_many([i32::MIN, 0]))?
        .sfixed64_values(|rb| rb.add_many([0, i64::MAX]))?
        .float_values(|rb| {
            rb.add(-0.0f32)?;
            rb.add_many([f32::from_bits(1), f32::INFINITY])
        })?
        .double_values(|rb| rb.add_many([f64::NEG_INFINITY, 0.0, f64::MAX]))?
        .enum_values(|rb| {
            rb.add(Level::LEVEL_UNSPECIFIED)?;
            rb.add_many([Level::MIN, Level::HIGH])?;
            rb.add(-77)
        })?;
    });
    let expected = pb::Unpacked {
        int32_values: vec![0, -1, i32::MIN, i32::MAX],
        int64_values: vec![i64::MIN, 0, i64::MAX],
        uint32_values: vec![0, u32::MAX],
        uint64_values: vec![0, u64::MAX],
        sint32_values: vec![i32::MIN, 0, i32::MAX],
        sint64_values: vec![i64::MIN, 0, i64::MAX],
        bool_values: vec![true, false],
        fixed32_values: vec![0, u32::MAX],
        fixed64_values: vec![0, u64::MAX],
        sfixed32_values: vec![i32::MIN, 0],
        sfixed64_values: vec![0, i64::MAX],
        float_values: vec![-0.0, f32::from_bits(1), f32::INFINITY],
        double_values: vec![f64::NEG_INFINITY, 0.0, f64::MAX],
        enum_values: vec![0, i32::MIN, 300, -77],
    };
    assert_eq!(actual, expected.encode_to_vec());
}

#[test]
fn maps_with_every_key_type() {
    // Keys are written in ascending order, matching `prost`'s `BTreeMap` iteration order. No key or value is the
    // default, so `prost` writes every key and value too.
    let actual = encode!(pm::MapsBuilder<'_, Vec<u8>>, |b| {
        b.int32_key(|m| {
            m.write_entry(i32::MIN, "min")?;
            m.write_entry(-1, "neg")?;
            m.write_entry(i32::MAX, "max")
        })?
        .int64_key(|m| {
            m.write_entry(i64::MIN, "min")?;
            m.write_entry(i64::MAX, "max")
        })?
        .uint32_key(|m| m.write_entry(u32::MAX, "max"))?
        .uint64_key(|m| {
            m.write_entry(1u64, "one")?;
            m.write_entry(u64::MAX, "max")
        })?
        .sint32_key(|m| {
            m.write_entry(i32::MIN, "min")?;
            m.write_entry(-1, "neg")?;
            m.write_entry(i32::MAX, "max")
        })?
        .sint64_key(|m| {
            m.write_entry(i64::MIN, "min")?;
            m.write_entry(i64::MAX, "max")
        })?
        .fixed32_key(|m| m.write_entry(u32::MAX, "max"))?
        .fixed64_key(|m| m.write_entry(u64::MAX, "max"))?
        .sfixed32_key(|m| {
            m.write_entry(i32::MIN, "min")?;
            m.write_entry(i32::MAX, "max")
        })?
        .sfixed64_key(|m| {
            m.write_entry(i64::MIN, "min")?;
            m.write_entry(-1, "neg")
        })?
        .bool_key(|m| m.write_entry(true, "yes"))?
        .string_key(|m| {
            m.write_entry("a", "x")?;
            m.write_entry("ü", "🦀")
        })?;
    });
    let s = |v: &str| v.to_string();
    let expected = pb::Maps {
        int32_key: [(i32::MIN, s("min")), (-1, s("neg")), (i32::MAX, s("max"))].into(),
        int64_key: [(i64::MIN, s("min")), (i64::MAX, s("max"))].into(),
        uint32_key: [(u32::MAX, s("max"))].into(),
        uint64_key: [(1, s("one")), (u64::MAX, s("max"))].into(),
        sint32_key: [(i32::MIN, s("min")), (-1, s("neg")), (i32::MAX, s("max"))].into(),
        sint64_key: [(i64::MIN, s("min")), (i64::MAX, s("max"))].into(),
        fixed32_key: [(u32::MAX, s("max"))].into(),
        fixed64_key: [(u64::MAX, s("max"))].into(),
        sfixed32_key: [(i32::MIN, s("min")), (i32::MAX, s("max"))].into(),
        sfixed64_key: [(i64::MIN, s("min")), (-1, s("neg"))].into(),
        bool_key: [(true, s("yes"))].into(),
        string_key: [(s("a"), s("x")), (s("ü"), s("🦀"))].into(),
        ..Default::default()
    };
    assert_eq!(actual, expected.encode_to_vec());
}

#[test]
fn maps_with_every_value_type() {
    use pm::Level;

    let actual = encode!(pm::MapsBuilder<'_, Vec<u8>>, |b| {
        b.int32_value(|m| {
            m.write_entry("max", i32::MAX)?;
            m.write_entry("min", i32::MIN)
        })?
        .sint64_value(|m| m.write_entry("min", i64::MIN))?
        .fixed64_value(|m| m.write_entry("max", u64::MAX))?
        .float_value(|m| {
            m.write_entry("inf", f32::INFINITY)?;
            m.write_entry("sub", f32::from_bits(1))
        })?
        .double_value(|m| m.write_entry("neg", -1.5f64))?
        .bool_value(|m| m.write_entry("t", true))?
        .bytes_value(|m| {
            m.write_entry("all", (0..=255).collect::<Vec<u8>>())?;
            m.write_entry("one", [7])
        })?
        .enum_value(|m| {
            m.write_entry("high", Level::HIGH)?;
            m.write_entry("min", Level::MIN)?;
            m.write_entry("raw", 4242)
        })?
        .message_value(|m| {
            m.write_entry("a", |blob| {
                blob.data([1])?;
                Ok(())
            })?;
            m.write_entry("big", |blob| {
                blob.data([9; 300])?;
                Ok(())
            })
        })?
        .sint32_message_value(|m| {
            m.write_entry(i32::MIN, |blob| {
                blob.data([2])?;
                Ok(())
            })?;
            m.write_entry(-1, |blob| {
                blob.data([3])?;
                Ok(())
            })
        })?;
    });
    let s = |v: &str| v.to_string();
    let expected = pb::Maps {
        int32_value: [(s("max"), i32::MAX), (s("min"), i32::MIN)].into(),
        sint64_value: [(s("min"), i64::MIN)].into(),
        fixed64_value: [(s("max"), u64::MAX)].into(),
        float_value: [(s("inf"), f32::INFINITY), (s("sub"), f32::from_bits(1))].into(),
        double_value: [(s("neg"), -1.5)].into(),
        bool_value: [(s("t"), true)].into(),
        bytes_value: [(s("all"), (0..=255).collect()), (s("one"), vec![7])].into(),
        enum_value: [(s("high"), 300), (s("min"), i32::MIN), (s("raw"), 4242)].into(),
        message_value: [
            (s("a"), pb::Blob { data: vec![1] }),
            (s("big"), pb::Blob { data: vec![9; 300] }),
        ]
        .into(),
        sint32_message_value: [
            (i32::MIN, pb::Blob { data: vec![2] }),
            (-1, pb::Blob { data: vec![3] }),
        ]
        .into(),
        ..Default::default()
    };
    assert_eq!(actual, expected.encode_to_vec());
}

#[test]
fn map_entries_with_default_keys_and_values() {
    use pm::Level;

    // `piecemeal` writes default keys and values inside map entries, which `prost` elides; both decode the same.
    let actual = encode!(pm::MapsBuilder<'_, Vec<u8>>, |b| {
        b.int32_key(|m| m.write_entry(0, ""))?
            .sint64_key(|m| m.write_entry(0, "zero"))?
            .fixed32_key(|m| m.write_entry(0u32, "zero"))?
            .bool_key(|m| {
                m.write_entry(false, "no")?;
                m.write_entry(true, "")
            })?
            .string_key(|m| m.write_entry("", ""))?
            .float_value(|m| m.write_entry("z", 0.0f32))?
            .bytes_value(|m| m.write_entry("", []))?
            .enum_value(|m| m.write_entry("u", Level::LEVEL_UNSPECIFIED))?
            .message_value(|m| m.write_entry("", |_| Ok(())))?;
    });
    // The first entry is written in full: tag, entry length, key (`08 00`), and value (`12 00`).
    assert_eq!(actual[..6], [0x0a, 0x04, 0x08, 0x00, 0x12, 0x00]);
    let expected = pb::Maps {
        int32_key: [(0, String::new())].into(),
        sint64_key: [(0, "zero".into())].into(),
        fixed32_key: [(0, "zero".into())].into(),
        bool_key: [(false, "no".into()), (true, String::new())].into(),
        string_key: [(String::new(), String::new())].into(),
        float_value: [("z".into(), 0.0)].into(),
        bytes_value: [(String::new(), Vec::new())].into(),
        enum_value: [("u".into(), 0)].into(),
        message_value: [(String::new(), pb::Blob::default())].into(),
        ..Default::default()
    };
    assert_eq!(pb::Maps::decode(actual.as_slice()).unwrap(), expected);
}

#[test]
fn oneof_every_variant() {
    use pb::oneofs::Choice;
    use pm::Level;

    // Oneof members are always written when set, even with default values, by both `piecemeal` and `prost`.
    macro_rules! check_variant {
        ($method:ident($($arg:tt)*) => $expected:expr) => {{
            let actual = encode!(pm::OneofsBuilder<'_, Vec<u8>>, |b| {
                b.choice(|c| c.$method($($arg)*))?;
            });
            let expected = pb::Oneofs { choice: Some($expected) };
            assert_eq!(actual, expected.encode_to_vec(), "{expected:?}");
        }};
    }

    check_variant!(int32_choice(0) => Choice::Int32Choice(0));
    check_variant!(int32_choice(-1) => Choice::Int32Choice(-1));
    check_variant!(sint64_choice(0) => Choice::Sint64Choice(0));
    check_variant!(sint64_choice(i64::MIN) => Choice::Sint64Choice(i64::MIN));
    check_variant!(fixed32_choice(0u32) => Choice::Fixed32Choice(0));
    check_variant!(fixed32_choice(u32::MAX) => Choice::Fixed32Choice(u32::MAX));
    check_variant!(double_choice(0.0) => Choice::DoubleChoice(0.0));
    check_variant!(double_choice(f64::NEG_INFINITY) => Choice::DoubleChoice(f64::NEG_INFINITY));
    check_variant!(bool_choice(false) => Choice::BoolChoice(false));
    check_variant!(bool_choice(true) => Choice::BoolChoice(true));
    check_variant!(string_choice("") => Choice::StringChoice(String::new()));
    check_variant!(string_choice("ünï") => Choice::StringChoice("ünï".into()));
    check_variant!(bytes_choice([]) => Choice::BytesChoice(Vec::new()));
    check_variant!(bytes_choice([0xff; 128]) => Choice::BytesChoice(vec![0xff; 128]));
    check_variant!(enum_choice(Level::LEVEL_UNSPECIFIED) => Choice::EnumChoice(0));
    check_variant!(enum_choice(Level::MIN) => Choice::EnumChoice(i32::MIN));
    check_variant!(enum_choice(99) => Choice::EnumChoice(99));
    check_variant!(message_choice(|_| Ok(())) => Choice::MessageChoice(pb::Blob::default()));
    check_variant!(
        message_choice(|m| {
            m.data([1; 127])?;
            Ok(())
        }) => Choice::MessageChoice(pb::Blob { data: vec![1; 127] })
    );

    // Not setting the oneof writes nothing.
    let mut scratch = ScratchWriter::new(Vec::new());
    let mut actual = Vec::new();
    pm::OneofsBuilder::new(&mut scratch)
        .finish(&mut actual)
        .unwrap();
    assert!(actual.is_empty());
}

#[test]
fn proto2_required_optional_and_defaults() {
    use pm2::Mode;

    // Only required fields set.
    let actual = encode!(pm2::Proto2Builder<'_, Vec<u8>>, |b| {
        b.req_int32(0)?.req_string("")?.req_message(|m| {
            m.id(0)?;
            Ok(())
        })?;
    });
    let expected = pb2::Proto2 {
        req_int32: 0,
        req_string: String::new(),
        req_message: pb2::Inner { id: 0 },
        ..Default::default()
    };
    assert_eq!(actual, expected.encode_to_vec());
    // Unset optional fields decode to their declared defaults.
    let decoded = pb2::Proto2::decode(actual.as_slice()).unwrap();
    assert_eq!(decoded.def_int32(), 42);
    assert_eq!(decoded.def_string(), "hello");
    assert_eq!(decoded.def_mode(), pb2::Mode::B);
    assert_eq!(decoded.def_double(), -1.5);
    assert_eq!(decoded.def_bytes(), b"\x00\xff");
    assert_eq!(decoded.opt_int32, None);

    // Every field set, including optional fields explicitly set to zero values and to their declared defaults: proto2
    // has explicit presence, so `prost` writes them all too.
    let actual = encode!(pm2::Proto2Builder<'_, Vec<u8>>, |b| {
        b.req_int32(i32::MIN)?
            .req_string("ẞ")?
            .req_message(|m| {
                m.id(-1)?;
                Ok(())
            })?
            .opt_int32(0)?
            .opt_string("")?
            .def_int32(42)?
            .def_string("hello")?
            .def_mode(Mode::MODE_B)?
            .def_double(-1.5)?
            .def_bytes([0x00, 0xff])?
            .opt_sint64(i64::MIN)?
            .unpacked(|rb| {
                rb.add(0)?;
                rb.add_many([-1, i32::MAX])
            })?
            .packed(|rb| {
                rb.add_many([0, -1])?;
                rb.add(i32::MIN)
            })?
            .modes(|rb| {
                rb.add(Mode::MODE_A)?;
                rb.add_many([Mode::MODE_B, Mode::MODE_A])
            })?;
    });
    let expected = pb2::Proto2 {
        req_int32: i32::MIN,
        req_string: "ẞ".into(),
        req_message: pb2::Inner { id: -1 },
        opt_int32: Some(0),
        opt_string: Some(String::new()),
        def_int32: Some(42),
        def_string: Some("hello".into()),
        def_mode: Some(2),
        def_double: Some(-1.5),
        def_bytes: Some(vec![0x00, 0xff]),
        opt_sint64: Some(i64::MIN),
        unpacked: vec![0, -1, i32::MAX],
        packed: vec![0, -1, i32::MIN],
        modes: vec![1, 2, 1],
    };
    assert_eq!(actual, expected.encode_to_vec());
    assert_eq!(pb2::Proto2::decode(actual.as_slice()).unwrap(), expected);
}

#[test]
fn length_delimited_stream_from_reused_scratch_writer() {
    // Several messages of different sizes (crossing the one- and two-byte length prefix boundaries), written
    // length-delimited into one stream with a single scratch writer, decode back one by one.
    let sizes = [
        0usize, 1, 125, 126, 127, 128, 16_381, 16_382, 16_383, 16_384,
    ];
    let mut scratch = ScratchWriter::new(Vec::new());
    let mut stream = Vec::new();
    let mut expected_stream = Vec::new();
    for &len in &sizes {
        let data = vec![0x42u8; len];
        let mut b = pm::BlobHolderBuilder::new(&mut scratch);
        b.raw(&data).unwrap();
        b.finish_length_delimited(&mut stream).unwrap();
        let expected = pb::BlobHolder {
            blob: None,
            raw: data,
        };
        expected
            .encode_length_delimited(&mut expected_stream)
            .unwrap();
    }
    // `piecemeal` writes the empty `raw` field explicitly; `prost` elides it.
    assert_eq!(stream[..3], [0x02, 0x12, 0x00]);
    assert_eq!(expected_stream[..1], [0x00]);
    assert_eq!(stream[3..], expected_stream[1..]);

    let mut buf = stream.as_slice();
    for &len in &sizes {
        let decoded = pb::BlobHolder::decode_length_delimited(&mut buf).unwrap();
        assert_eq!(decoded.raw.len(), len);
    }
    assert!(buf.is_empty());
}
