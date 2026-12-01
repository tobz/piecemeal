//! Runtime tests for generated builders.
//!
//! These tests verify that the generated code not only compiles but also works correctly at runtime. They use `prost`
//! to decode the `piecemeal`-encoded bytes and verify that the decoded values match the original inputs.

use piecemeal::ScratchWriter;
use prost::Message;

use crate::prost_protos;
use crate::protos;

mod edge_values;
mod property;

#[test]
fn scalar_types_roundtrip() {
    use prost_protos::scalars::all_scalar_types::AllScalarTypes;
    use protos::scalars::all_scalar_types::AllScalarTypesBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = AllScalarTypesBuilder::new(&mut scratch_writer);
    builder
        .int32_field(42)
        .unwrap()
        .int64_field(123456789)
        .unwrap()
        .uint32_field(100)
        .unwrap()
        .uint64_field(200)
        .unwrap()
        .sint32_field(-50)
        .unwrap()
        .sint64_field(-100)
        .unwrap()
        .bool_field(true)
        .unwrap()
        .fixed32_field(1000)
        .unwrap()
        .fixed64_field(2000)
        .unwrap()
        .sfixed32_field(-500)
        .unwrap()
        .sfixed64_field(-1000)
        .unwrap()
        .float_field(3.125)
        .unwrap()
        .double_field(2.625)
        .unwrap()
        .string_field("hello")
        .unwrap()
        .bytes_field([1, 2, 3, 4])
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    // Decode with prost and verify
    let decoded = AllScalarTypes::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.int32_field, 42);
    assert_eq!(decoded.int64_field, 123456789);
    assert_eq!(decoded.uint32_field, 100);
    assert_eq!(decoded.uint64_field, 200);
    assert_eq!(decoded.sint32_field, -50);
    assert_eq!(decoded.sint64_field, -100);
    assert!(decoded.bool_field);
    assert_eq!(decoded.fixed32_field, 1000);
    assert_eq!(decoded.fixed64_field, 2000);
    assert_eq!(decoded.sfixed32_field, -500);
    assert_eq!(decoded.sfixed64_field, -1000);
    assert_eq!(decoded.float_field, 3.125);
    assert_eq!(decoded.double_field, 2.625);
    assert_eq!(decoded.string_field, "hello");
    assert_eq!(decoded.bytes_field, vec![1, 2, 3, 4]);
}

#[test]
fn enum_roundtrip() {
    use prost_protos::enums::basic_enum::MessageWithEnum;
    use protos::enums::basic_enum::{MessageWithEnumBuilder, Status};

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MessageWithEnumBuilder::new(&mut scratch_writer);
    builder
        .status(Status::ACTIVE)
        .unwrap()
        .name("test")
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MessageWithEnum::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.status, 1); // ACTIVE = 1
    assert_eq!(decoded.name, "test");
}

#[test]
fn oneof_scalar_variant_roundtrip() {
    use prost_protos::oneofs::basic_oneof::{MessageWithOneof, message_with_oneof::Payload};
    use protos::oneofs::basic_oneof::MessageWithOneofBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MessageWithOneofBuilder::new(&mut scratch_writer);
    builder
        .name("test")
        .unwrap()
        .payload(|p| p.text_value("hello"))
        .unwrap()
        .other_field(42)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MessageWithOneof::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "test");
    assert_eq!(decoded.other_field, 42);
    assert!(matches!(decoded.payload, Some(Payload::TextValue(ref s)) if s == "hello"));
}

#[test]
fn oneof_int_variant_roundtrip() {
    use prost_protos::oneofs::basic_oneof::{MessageWithOneof, message_with_oneof::Payload};
    use protos::oneofs::basic_oneof::MessageWithOneofBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MessageWithOneofBuilder::new(&mut scratch_writer);
    builder
        .name("test")
        .unwrap()
        .payload(|p| p.int_value(12345))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MessageWithOneof::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "test");
    assert!(matches!(decoded.payload, Some(Payload::IntValue(12345))));
}

#[test]
fn oneof_message_variant_roundtrip() {
    use prost_protos::oneofs::basic_oneof::{MessageWithOneof, message_with_oneof::Payload};
    use protos::oneofs::basic_oneof::MessageWithOneofBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MessageWithOneofBuilder::new(&mut scratch_writer);
    builder
        .name("test")
        .unwrap()
        .payload(|p| {
            p.message_value(|m| {
                m.value("inner")?.count(10)?;
                Ok(())
            })
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MessageWithOneof::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "test");
    match decoded.payload {
        Some(Payload::MessageValue(inner)) => {
            assert_eq!(inner.value, "inner");
            assert_eq!(inner.count, 10);
        }
        _ => panic!("Expected MessageValue variant"),
    }
}

#[test]
fn multiple_oneofs_roundtrip() {
    use prost_protos::oneofs::basic_oneof::{
        MessageWithMultipleOneofs,
        message_with_multiple_oneofs::{FirstChoice, SecondChoice},
    };
    use protos::oneofs::basic_oneof::MessageWithMultipleOneofsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MessageWithMultipleOneofsBuilder::new(&mut scratch_writer);
    builder
        .first_choice(|c| c.option_a("chosen"))
        .unwrap()
        .second_choice(|c| c.amount(123.456))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MessageWithMultipleOneofs::decode(output.as_slice()).unwrap();

    assert!(matches!(decoded.first_choice, Some(FirstChoice::OptionA(ref s)) if s == "chosen"));
    assert!(
        matches!(decoded.second_choice, Some(SecondChoice::Amount(v)) if (v - 123.456).abs() < 0.001)
    );
}

#[test]
fn same_name_oneofs_first_roundtrip() {
    use prost_protos::oneofs::same_name_oneofs::{First, first::Payload};
    use protos::oneofs::same_name_oneofs::FirstBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    let mut builder = FirstBuilder::new(&mut scratch_writer);
    builder.payload(|p| p.number(-7)).unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = First {
        payload: Some(Payload::Number(-7)),
    };
    assert_eq!(output, expected.encode_to_vec());
    assert_eq!(First::decode(output.as_slice()).unwrap(), expected);
}

#[test]
fn same_name_oneofs_second_roundtrip() {
    use prost_protos::oneofs::same_name_oneofs::{First, Second, first, second};
    use protos::oneofs::same_name_oneofs::SecondBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    let mut builder = SecondBuilder::new(&mut scratch_writer);
    builder
        .payload(|p| p.first(|f| f.payload(|fp| fp.text("hello")).map(|_| ())))
        .unwrap()
        .nested(|n| {
            n.payload(|np| np.amount(2.5))?;
            Ok(())
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = Second {
        payload: Some(second::Payload::First(First {
            payload: Some(first::Payload::Text("hello".to_string())),
        })),
        nested: Some(Box::new(second::Nested {
            payload: Some(second::nested::Payload::Amount(2.5)),
        })),
    };
    assert_eq!(output, expected.encode_to_vec());
    assert_eq!(Second::decode(output.as_slice()).unwrap(), expected);
}

#[test]
fn same_name_oneofs_nested_roundtrip() {
    use prost_protos::oneofs::same_name_oneofs::{Second, second};
    use protos::oneofs::same_name_oneofs::second::NestedBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    // The nested message's oneof refers back to its parent, whose own `payload` oneof is a distinct builder type.
    let mut builder = NestedBuilder::new(&mut scratch_writer);
    builder
        .payload(|p| p.parent(|parent| parent.payload(|pp| pp.flag(true)).map(|_| ())))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = second::Nested {
        payload: Some(second::nested::Payload::Parent(Box::new(Second {
            payload: Some(second::Payload::Flag(true)),
            nested: None,
        }))),
    };
    assert_eq!(output, expected.encode_to_vec());
    assert_eq!(second::Nested::decode(output.as_slice()).unwrap(), expected);
}

#[test]
fn keyword_named_messages_roundtrip() {
    use prost_protos::oneofs::keyword_messages::{Match, Ref, Type, r#match, r#ref, r#type};
    use protos::oneofs::keyword_messages::{MatchBuilder, RefBuilder, TypeBuilder, ref_};

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    let mut builder = TypeBuilder::new(&mut scratch_writer);
    builder.kind(|k| k.b("bee")).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = Type {
        kind: Some(r#type::Kind::B("bee".to_string())),
    };
    assert_eq!(output, expected.encode_to_vec());

    let mut builder = MatchBuilder::new(&mut scratch_writer);
    builder.v(|v| v.x(7)).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = Match {
        v: Some(r#match::V::X(7)),
    };
    assert_eq!(output, expected.encode_to_vec());

    // Nested types of a keyword-named message live in a sanitized submodule (`ref_`).
    let mut builder = RefBuilder::new(&mut scratch_writer);
    builder
        .inner(|i| i.z(1).map(|_| ()))
        .unwrap()
        .kind(ref_::Kind::KIND_OTHER)
        .unwrap()
        .target(|t| t.r#type(|ty| ty.kind(|k| k.a(2)).map(|_| ())))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = Ref {
        inner: Some(r#ref::Inner { z: 1 }),
        kind: r#ref::Kind::Other as i32,
        target: Some(r#ref::Target::Type(Type {
            kind: Some(r#type::Kind::A(2)),
        })),
    };
    assert_eq!(output, expected.encode_to_vec());
}

#[test]
fn oneof_message_named_like_child_package_roundtrip() {
    use prost_protos::oneofs::child_package::{Other, other, other_package::Sub};
    use protos::oneofs::child_package::{OtherBuilder, other::SubBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    let mut builder = OtherBuilder::new(&mut scratch_writer);
    builder.payload(|p| p.s("hi")).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = Other {
        payload: Some(other::Payload::S("hi".to_string())),
    };
    assert_eq!(output, expected.encode_to_vec());

    let mut builder = SubBuilder::new(&mut scratch_writer);
    builder.z(3).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, Sub { z: 3 }.encode_to_vec());
}

#[test]
fn reserved_name_matching_snake_cased_field_roundtrip() {
    use prost_protos::edge_cases::reserved_snake_case_name::{Outer, outer::Inner};
    use protos::edge_cases::reserved_snake_case_name::OuterBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    let mut builder = OuterBuilder::new(&mut scratch_writer);
    builder
        .i(|i| i.foo_bar(6).map(|_| ()))
        .unwrap()
        .bar_baz(5)
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = Outer {
        bar_baz: Some(5),
        i: Some(Inner { foo_bar: Some(6) }),
    };
    assert_eq!(output, expected.encode_to_vec());
}

#[test]
fn nested_message_roundtrip() {
    use prost_protos::messages::nested_messages::Outer;
    use protos::messages::nested_messages::OuterBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = OuterBuilder::new(&mut scratch_writer);
    builder
        .name("outer")
        .unwrap()
        .middle(|middle| {
            middle.label("middle")?.inner(|inner| {
                inner.value("inner_value")?.count(42)?;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = Outer::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "outer");
    let middle = decoded.middle.expect("middle should be set");
    assert_eq!(middle.label, "middle");
    let inner = middle.inner.expect("inner should be set");
    assert_eq!(inner.value, "inner_value");
    assert_eq!(inner.count, 42);
}

#[test]
fn repeated_scalars_roundtrip() {
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        .int32_values(|rb| rb.add_many([1, 2, 3]))
        .unwrap()
        .string_values(|rb| rb.add_many(["a", "b", "c"]))
        .unwrap()
        .double_values(|rb| rb.add_many([1.0, 2.0, 3.0]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = RepeatedScalars::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.int32_values, vec![1, 2, 3]);
    assert_eq!(decoded.string_values, vec!["a", "b", "c"]);
    assert_eq!(decoded.double_values, vec![1.0, 2.0, 3.0]);
}

#[test]
fn map_roundtrip() {
    use prost_protos::maps::map_scalar_scalar::MapKeyScalar;
    use protos::maps::map_scalar_scalar::MapKeyScalarBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MapKeyScalarBuilder::new(&mut scratch_writer);
    builder
        .string_to_string(|m| m.write_entry("key1", "value1"))
        .unwrap();
    builder
        .string_to_string(|m| m.write_entry("key2", "value2"))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapKeyScalar::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.string_to_string.len(), 2);
    assert_eq!(
        decoded.string_to_string.get("key1"),
        Some(&"value1".to_string())
    );
    assert_eq!(
        decoded.string_to_string.get("key2"),
        Some(&"value2".to_string())
    );
}

#[test]
fn map_with_message_value_roundtrip() {
    use prost_protos::maps::map_scalar_message::MapKeyMessage;
    use protos::maps::map_scalar_message::MapKeyMessageBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MapKeyMessageBuilder::new(&mut scratch_writer);
    builder
        .string_to_message(|m| {
            m.write_entry("key1", |inner| {
                inner.name("test_name")?.value(42)?;
                Ok(())
            })
        })
        .unwrap();
    builder
        .string_to_message(|m| {
            m.write_entry("key2", |inner| {
                inner.name("another_name")?.value(100)?;
                Ok(())
            })
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapKeyMessage::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.string_to_message.len(), 2);
    let entry1 = decoded
        .string_to_message
        .get("key1")
        .expect("key1 should exist");
    assert_eq!(entry1.name, "test_name");
    assert_eq!(entry1.value, 42);
    let entry2 = decoded
        .string_to_message
        .get("key2")
        .expect("key2 should exist");
    assert_eq!(entry2.name, "another_name");
    assert_eq!(entry2.value, 100);
}

#[test]
fn import_roundtrip() {
    use prost_protos::imports::importing_file::ImportingMessage;
    use protos::imports::base_types::BaseEnum;
    use protos::imports::importing_file::ImportingMessageBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = ImportingMessageBuilder::new(&mut scratch_writer);
    builder
        .extra_field("extra")
        .unwrap()
        .status(BaseEnum::BASE_VALUE_ONE)
        .unwrap()
        .base(|base| {
            base.id("id-123")?.timestamp(1234567890)?;
            Ok(())
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = ImportingMessage::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.extra_field, "extra");
    assert_eq!(decoded.status, 1); // BASE_VALUE_ONE = 1
    let base = decoded.base.expect("base should be set");
    assert_eq!(base.id, "id-123");
    assert_eq!(base.timestamp, 1234567890);
}

#[test]
fn reserved_keywords_roundtrip() {
    use prost_protos::edge_cases::reserved_keywords::KeywordMessage;
    use protos::edge_cases::reserved_keywords::KeywordMessageBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = KeywordMessageBuilder::new(&mut scratch_writer);
    // All these field names are Rust keywords: piecemeal escapes them as raw identifiers, except for `self` and `crate`,
    // which can't be raw identifiers and get a trailing underscore (matching prost).
    builder
        .r#type("a type")
        .unwrap()
        .r#match(42)
        .unwrap()
        .self_("self value")
        .unwrap()
        .r#mod(100)
        .unwrap()
        .r#fn(200)
        .unwrap()
        .r#impl("impl value")
        .unwrap()
        .r#pub(false)
        .unwrap()
        .r#use(300)
        .unwrap()
        .crate_("crate value")
        .unwrap()
        // Keywords added in the 2018 edition, and reserved keywords.
        .r#async(10)
        .unwrap()
        .r#await(11)
        .unwrap()
        .r#dyn(12)
        .unwrap()
        .r#try(13)
        .unwrap()
        .r#macro(14)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = KeywordMessage::decode(output.as_slice()).unwrap();
    assert_eq!(
        (
            decoded.r#async,
            decoded.r#await,
            decoded.r#dyn,
            decoded.r#try,
            decoded.r#macro
        ),
        (10, 11, 12, 13, 14)
    );

    // Prost uses r#keyword syntax for reserved keywords
    assert_eq!(decoded.r#type, "a type");
    assert_eq!(decoded.r#match, 42);
    assert_eq!(decoded.self_, "self value"); // self and crate can't use r# syntax
    assert_eq!(decoded.r#mod, 100);
    assert_eq!(decoded.r#fn, 200);
    assert_eq!(decoded.r#impl, "impl value");
    assert!(!decoded.r#pub);
    assert_eq!(decoded.r#use, 300);
    assert_eq!(decoded.crate_, "crate value"); // self and crate can't use r# syntax
}

#[test]
fn value_conversions_roundtrip() {
    // Every kind of field accepts owned values, references, and borrowed collections of its Rust types, and integer
    // fields accept narrower integers that convert losslessly.
    use std::{borrow::Cow, sync::Arc};

    use prost_protos::edge_cases::value_conversions as pb;
    use protos::edge_cases::value_conversions as pm;

    let name = String::from("name");
    let tags: Vec<String> = vec!["a".into(), "b".into()];
    let borrowed_tags: Vec<&str> = vec!["c"];
    let blobs: Vec<Vec<u8>> = vec![vec![1, 2], vec![3]];
    let counts: Vec<u32> = vec![1, u32::MAX];
    let sizes: Vec<u16> = vec![7];
    let weights: Vec<f32> = vec![0.5];
    let label_key = String::from("key");
    let label_value = String::from("value");

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = pm::ConversionsBuilder::new(&mut scratch_writer);
    builder
        .name(&name)
        .unwrap()
        .data(vec![9u8, 8])
        .unwrap()
        .ratio(1.5)
        .unwrap()
        .score(f64::from(2.5f32))
        .unwrap()
        .total(i64::from(u32::MAX))
        .unwrap()
        .tags(|r| {
            r.add_many(&tags)?;
            r.add_many(tags.iter())?;
            r.add_many(&borrowed_tags)?;
            r.add(&name)?;
            r.add(Cow::Borrowed("cow"))?;
            r.add(Arc::<str>::from("arc"))
        })
        .unwrap()
        .blobs(|r| {
            r.add_many(&blobs)?;
            r.add([4u8, 5])?;
            r.add(&b"six"[..])
        })
        .unwrap()
        .counts(|r| {
            r.add_many(&counts)?;
            r.add(-1i8)
        })
        .unwrap()
        .sizes(|r| r.add_many(sizes.iter()))
        .unwrap()
        .weights(|r| r.add_many(&weights))
        .unwrap();
    builder
        .labels(|m| m.write_entry(&label_key, &label_value))
        .unwrap();
    builder
        .labels(|m| m.write_entry("other", String::from("x")))
        .unwrap();
    builder.chunks(|m| m.write_entry(3u32, &blobs[0])).unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::Conversions::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "name");
    assert_eq!(decoded.data, [9, 8]);
    assert_eq!(decoded.ratio, 1.5);
    assert_eq!(decoded.score, 2.5);
    assert_eq!(decoded.total, i64::from(u32::MAX));
    assert_eq!(
        decoded.tags,
        ["a", "b", "a", "b", "c", "name", "cow", "arc"]
    );
    assert_eq!(
        decoded.blobs,
        [vec![1, 2], vec![3], vec![4, 5], b"six".to_vec()]
    );
    assert_eq!(decoded.counts, [1, i64::from(u32::MAX), -1]);
    assert_eq!(decoded.sizes, [7]);
    assert_eq!(decoded.weights, [0.5]);
    assert_eq!(decoded.labels.len(), 2);
    assert_eq!(decoded.labels["key"], "value");
    assert_eq!(decoded.labels["other"], "x");
    assert_eq!(decoded.chunks[&3], [1, 2]);
}

#[test]
fn runtime_name_collisions_roundtrip() {
    // Messages named like runtime items (`Bytes`, `Writer`, `ScratchWriter`, `Varint`, `Enum`, `MessageBuilder`),
    // standard library items (`Result`, `Option`, `Ok`, `Default`), and builder generic parameters (`S`, `F`, `W`) keep
    // their names, and their builders work.
    use prost_protos::edge_cases::runtime_name_collisions as pb;
    use protos::edge_cases::runtime_name_collisions as pm;

    let mut scratch_writer = ScratchWriter::new(Vec::new());

    // Bytes / Writer / ScratchWriter.
    let mut builder = pm::ScratchWriterBuilder::new(&mut scratch_writer);
    builder
        .writer(|w| {
            w.bytes(|b| {
                b.data([1, 2, 3])?.text("text")?;
                Ok(())
            })?
            .add_many(|b| {
                b.text("first")?;
                Ok(())
            })?
            .add_many(|b| {
                b.data([4])?;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::ScratchWriter::decode(output.as_slice()).unwrap();
    let writer = decoded.writer.unwrap();
    let bytes = writer.bytes.unwrap();
    assert_eq!(bytes.data, [1, 2, 3]);
    assert_eq!(bytes.text, "text");
    assert_eq!(writer.many.len(), 2);
    assert_eq!(writer.many[0].text, "first");
    assert_eq!(writer.many[1].data, [4]);

    // Result / Option / Enum / Varint, including a oneof and enums.
    let mut builder = pm::ResultBuilder::new(&mut scratch_writer);
    builder
        .option(|o| {
            o.value(|e| {
                e.value(pm::Enumeration::ENUMERATION_ONE)?
                    .values(|r| {
                        r.add_many([
                            pm::Enumeration::ENUMERATION_TWO,
                            pm::Enumeration::ENUMERATION_ZERO,
                        ])
                    })?
                    .by_name(|m| m.write_entry("two", pm::Enumeration::ENUMERATION_TWO))?;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap()
        .outcome(|o| {
            o.ok(|v| {
                v.a(-7)?.packed(|r| r.add_many([1, 2, 3]))?.b(-300)?;
                Ok(())
            })
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::Result::decode(output.as_slice()).unwrap();
    let e = decoded.option.unwrap().value.unwrap();
    assert_eq!(e.value, pb::Enumeration::One as i32);
    assert_eq!(
        e.values,
        [pb::Enumeration::Two as i32, pb::Enumeration::Zero as i32]
    );
    assert_eq!(e.by_name.get("two"), Some(&(pb::Enumeration::Two as i32)));
    match decoded.outcome {
        Some(pb::result::Outcome::Ok(v)) => {
            assert_eq!(v.a, -7);
            assert_eq!(v.packed, [1, 2, 3]);
            assert_eq!(v.b, -300);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    // MessageBuilder, with a nested message referring back to its parent and to a sibling.
    let mut builder = pm::MessageBuilderBuilder::new(&mut scratch_writer);
    builder
        .results(|m| {
            m.write_entry("err", |r| {
                r.outcome(|o| o.err("bad"))?;
                Ok(())
            })
        })
        .unwrap();
    builder.names(|m| m.write_entry(5, "five")).unwrap();
    builder
        .nested(|n| {
            n.outer(|m| {
                m.names(|m| m.write_entry(6, "six"))?;
                Ok(())
            })?
            .result(|r| {
                r.outcome(|o| o.err("nested"))?;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::MessageBuilder::decode(output.as_slice()).unwrap();
    assert!(matches!(
        decoded.results.get("err").and_then(|r| r.outcome.as_ref()),
        Some(pb::result::Outcome::Err(s)) if s == "bad"
    ));
    assert_eq!(decoded.names.get(&5).map(String::as_str), Some("five"));
    let nested = decoded.nested.unwrap();
    assert_eq!(
        nested.outer.unwrap().names.get(&6).map(String::as_str),
        Some("six")
    );
    assert!(matches!(
        nested.result.and_then(|r| r.outcome),
        Some(pb::result::Outcome::Err(s)) if s == "nested"
    ));

    // S / F / W, named like the builders' generic parameters.
    let mut builder = pm::SBuilder::new(&mut scratch_writer);
    builder
        .f(|f| {
            f.w(|w| {
                w.value(42)?;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::S::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.f.unwrap().w.unwrap().value, 42);

    // Ok / Default.
    let mut builder = pm::DefaultBuilder::new(&mut scratch_writer);
    builder
        .ok(|ok| {
            ok.ok(true)?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish_length_delimited(&mut output).unwrap();
    let decoded = pb::Default::decode_length_delimited(output.as_slice()).unwrap();
    assert!(decoded.ok.unwrap().ok);
}

#[test]
fn repeated_scalars_complete_roundtrip() {
    // Tests all repeated field types including int64 and uint32 which were missing from the original test.
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        .int32_values(|rb| rb.add_many([1, 2, 3]))
        .unwrap()
        .int64_values(|rb| rb.add_many([100i64, 200, 300]))
        .unwrap()
        .string_values(|rb| rb.add_many(["a", "b", "c"]))
        .unwrap()
        .double_values(|rb| rb.add_many([1.5, 2.5, 3.5]))
        .unwrap()
        .uint32_values(|rb| rb.add_many([10u32, 20, 30]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = RepeatedScalars::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.int32_values, vec![1, 2, 3]);
    assert_eq!(decoded.int64_values, vec![100, 200, 300]);
    assert_eq!(decoded.string_values, vec!["a", "b", "c"]);
    assert_eq!(decoded.double_values, vec![1.5, 2.5, 3.5]);
    assert_eq!(decoded.uint32_values, vec![10, 20, 30]);
}

#[test]
fn repeated_scalars_transparent_conversion_roundtrip() {
    // Tests transparent conversion in repeated fields (e.g., i8 -> int32, u8 -> uint32).
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        // i8 values transparently converted to int32
        .int32_values(|rb| rb.add_many([1i8, 2i8, 3i8]))
        .unwrap()
        // i16 values transparently converted to int64
        .int64_values(|rb| rb.add_many([100i16, 200i16, 300i16]))
        .unwrap()
        .string_values(|rb| rb.add_many(["x", "y", "z"]))
        .unwrap()
        // f32 values transparently converted to double (f64)
        .double_values(|rb| rb.add_many([1.5f32, 2.5f32, 3.5f32]))
        .unwrap()
        // u8 values transparently converted to uint32
        .uint32_values(|rb| rb.add_many([10u8, 20u8, 30u8]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = RepeatedScalars::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.int32_values, vec![1, 2, 3]);
    assert_eq!(decoded.int64_values, vec![100, 200, 300]);
    assert_eq!(decoded.string_values, vec!["x", "y", "z"]);
    assert_eq!(decoded.double_values, vec![1.5, 2.5, 3.5]);
    assert_eq!(decoded.uint32_values, vec![10, 20, 30]);
}

#[test]
fn map_more_types_roundtrip() {
    // Tests various map key and value type combinations defined in map_more_types.proto.
    use prost_protos::maps::map_more_types::MapMoreTypes;
    use protos::maps::map_more_types::MapMoreTypesBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MapMoreTypesBuilder::new(&mut scratch_writer);

    // Integer key types
    builder
        .int32_to_string(|m| m.write_entry(42i32, "int32_value"))
        .unwrap();
    builder
        .int64_to_string(|m| m.write_entry(100i64, "int64_value"))
        .unwrap();
    builder
        .uint32_to_string(|m| m.write_entry(200u32, "uint32_value"))
        .unwrap();
    builder
        .uint64_to_string(|m| m.write_entry(300u64, "uint64_value"))
        .unwrap();
    builder
        .sint32_to_string(|m| m.write_entry(-50i32, "sint32_value"))
        .unwrap();
    builder
        .sint64_to_string(|m| m.write_entry(-100i64, "sint64_value"))
        .unwrap();

    // Fixed-width key types
    builder
        .fixed32_to_string(|m| m.write_entry(1000u32, "fixed32_value"))
        .unwrap();
    builder
        .fixed64_to_string(|m| m.write_entry(2000u64, "fixed64_value"))
        .unwrap();
    builder
        .sfixed32_to_string(|m| m.write_entry(-500i32, "sfixed32_value"))
        .unwrap();
    builder
        .sfixed64_to_string(|m| m.write_entry(-1000i64, "sfixed64_value"))
        .unwrap();

    // Bool key type
    builder
        .bool_to_string(|m| m.write_entry(true, "true_value"))
        .unwrap();
    builder
        .bool_to_string(|m| m.write_entry(false, "false_value"))
        .unwrap();

    // Various value types with string keys
    builder
        .string_to_int32(|m| m.write_entry("key_int32", 42i32))
        .unwrap();
    builder
        .string_to_int64(|m| m.write_entry("key_int64", 100i64))
        .unwrap();
    builder
        .string_to_double(|m| m.write_entry("key_double", 12.3456))
        .unwrap();
    builder
        .string_to_float(|m| m.write_entry("key_float", 2.5f32))
        .unwrap();
    builder
        .string_to_bool(|m| m.write_entry("key_bool", true))
        .unwrap();
    builder
        .string_to_bytes(|m| m.write_entry("key_bytes", &[1u8, 2, 3][..]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapMoreTypes::decode(output.as_slice()).unwrap();

    // Verify integer key types
    assert_eq!(
        decoded.int32_to_string.get(&42),
        Some(&"int32_value".to_string())
    );
    assert_eq!(
        decoded.int64_to_string.get(&100),
        Some(&"int64_value".to_string())
    );
    assert_eq!(
        decoded.uint32_to_string.get(&200),
        Some(&"uint32_value".to_string())
    );
    assert_eq!(
        decoded.uint64_to_string.get(&300),
        Some(&"uint64_value".to_string())
    );
    assert_eq!(
        decoded.sint32_to_string.get(&-50),
        Some(&"sint32_value".to_string())
    );
    assert_eq!(
        decoded.sint64_to_string.get(&-100),
        Some(&"sint64_value".to_string())
    );

    // Verify fixed-width key types
    assert_eq!(
        decoded.fixed32_to_string.get(&1000),
        Some(&"fixed32_value".to_string())
    );
    assert_eq!(
        decoded.fixed64_to_string.get(&2000),
        Some(&"fixed64_value".to_string())
    );
    assert_eq!(
        decoded.sfixed32_to_string.get(&-500),
        Some(&"sfixed32_value".to_string())
    );
    assert_eq!(
        decoded.sfixed64_to_string.get(&-1000),
        Some(&"sfixed64_value".to_string())
    );

    // Verify bool key type
    assert_eq!(
        decoded.bool_to_string.get(&true),
        Some(&"true_value".to_string())
    );
    assert_eq!(
        decoded.bool_to_string.get(&false),
        Some(&"false_value".to_string())
    );

    // Verify various value types
    assert_eq!(decoded.string_to_int32.get("key_int32"), Some(&42));
    assert_eq!(decoded.string_to_int64.get("key_int64"), Some(&100));
    assert!((decoded.string_to_double.get("key_double").unwrap() - 12.3456).abs() < 0.0001);
    assert!((decoded.string_to_float.get("key_float").unwrap() - 2.5).abs() < 0.001);
    assert_eq!(decoded.string_to_bool.get("key_bool"), Some(&true));
    assert_eq!(
        decoded.string_to_bytes.get("key_bytes"),
        Some(&vec![1u8, 2, 3])
    );
}

#[test]
fn repeated_all_types_roundtrip() {
    // Tests all repeated field types to ensure full coverage of wire type implementations.
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        .int32_values(|rb| rb.add_many([1, 2, 3]))
        .unwrap()
        .int64_values(|rb| rb.add_many([100i64, 200, 300]))
        .unwrap()
        .string_values(|rb| rb.add_many(["a", "b", "c"]))
        .unwrap()
        .double_values(|rb| rb.add_many([1.5, 2.5, 3.5]))
        .unwrap()
        .uint32_values(|rb| rb.add_many([10u32, 20, 30]))
        .unwrap()
        .sint32_values(|rb| rb.add_many([-1i32, -2, -3]))
        .unwrap()
        .sint64_values(|rb| rb.add_many([-100i64, -200, -300]))
        .unwrap()
        .fixed32_values(|rb| rb.add_many([1000u32, 2000, 3000]))
        .unwrap()
        .fixed64_values(|rb| rb.add_many([10000u64, 20000, 30000]))
        .unwrap()
        .sfixed32_values(|rb| rb.add_many([-10i32, -20, -30]))
        .unwrap()
        .sfixed64_values(|rb| rb.add_many([-100i64, -200, -300]))
        .unwrap()
        .float_values(|rb| rb.add_many([0.5f32, 1.5, 2.5]))
        .unwrap()
        .bool_values(|rb| rb.add_many([true, false, true]))
        .unwrap()
        .bytes_values(|rb| rb.add_many([&[1u8, 2][..], &[3, 4][..], &[5, 6][..]]))
        .unwrap()
        .uint64_values(|rb| rb.add_many([100u64, 200, 300]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = RepeatedScalars::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.int32_values, vec![1, 2, 3]);
    assert_eq!(decoded.int64_values, vec![100, 200, 300]);
    assert_eq!(decoded.string_values, vec!["a", "b", "c"]);
    assert_eq!(decoded.double_values, vec![1.5, 2.5, 3.5]);
    assert_eq!(decoded.uint32_values, vec![10, 20, 30]);
    assert_eq!(decoded.sint32_values, vec![-1, -2, -3]);
    assert_eq!(decoded.sint64_values, vec![-100, -200, -300]);
    assert_eq!(decoded.fixed32_values, vec![1000, 2000, 3000]);
    assert_eq!(decoded.fixed64_values, vec![10000, 20000, 30000]);
    assert_eq!(decoded.sfixed32_values, vec![-10, -20, -30]);
    assert_eq!(decoded.sfixed64_values, vec![-100, -200, -300]);
    assert_eq!(decoded.float_values, vec![0.5, 1.5, 2.5]);
    assert_eq!(decoded.bool_values, vec![true, false, true]);
    assert_eq!(
        decoded.bytes_values,
        vec![vec![1u8, 2], vec![3, 4], vec![5, 6]]
    );
    assert_eq!(decoded.uint64_values, vec![100, 200, 300]);
}

#[test]
fn map_transparent_conversion_roundtrip() {
    // Tests transparent conversion in map keys and values (e.g., i8 key -> int32 map).
    use prost_protos::maps::map_more_types::MapMoreTypes;
    use protos::maps::map_more_types::MapMoreTypesBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = MapMoreTypesBuilder::new(&mut scratch_writer);

    // i8 key transparently converted to int32
    builder
        .int32_to_string(|m| m.write_entry(42i8, "from_i8"))
        .unwrap();
    // i16 key transparently converted to int32
    builder
        .int32_to_string(|m| m.write_entry(100i16, "from_i16"))
        .unwrap();

    // i16 key transparently converted to int64
    builder
        .int64_to_string(|m| m.write_entry(200i16, "from_i16_to_i64"))
        .unwrap();
    // i32 key transparently converted to int64
    builder
        .int64_to_string(|m| m.write_entry(300i32, "from_i32_to_i64"))
        .unwrap();

    // u8 key transparently converted to uint32
    builder
        .uint32_to_string(|m| m.write_entry(50u8, "from_u8"))
        .unwrap();
    // u16 key transparently converted to uint64
    builder
        .uint64_to_string(|m| m.write_entry(60u16, "from_u16_to_u64"))
        .unwrap();

    // i8 value transparently converted to int32
    builder
        .string_to_int32(|m| m.write_entry("small", 42i8))
        .unwrap();
    // i16 value transparently converted to int64
    builder
        .string_to_int64(|m| m.write_entry("medium", 100i16))
        .unwrap();
    // f32 value transparently converted to double (f64)
    builder
        .string_to_double(|m| m.write_entry("float_to_double", 1.5f32))
        .unwrap();
    // u8 value transparently converted to float
    builder
        .string_to_float(|m| m.write_entry("u8_to_float", 100u8))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapMoreTypes::decode(output.as_slice()).unwrap();

    // Verify transparent key conversions
    assert_eq!(
        decoded.int32_to_string.get(&42),
        Some(&"from_i8".to_string())
    );
    assert_eq!(
        decoded.int32_to_string.get(&100),
        Some(&"from_i16".to_string())
    );
    assert_eq!(
        decoded.int64_to_string.get(&200),
        Some(&"from_i16_to_i64".to_string())
    );
    assert_eq!(
        decoded.int64_to_string.get(&300),
        Some(&"from_i32_to_i64".to_string())
    );
    assert_eq!(
        decoded.uint32_to_string.get(&50),
        Some(&"from_u8".to_string())
    );
    assert_eq!(
        decoded.uint64_to_string.get(&60),
        Some(&"from_u16_to_u64".to_string())
    );

    // Verify transparent value conversions
    assert_eq!(decoded.string_to_int32.get("small"), Some(&42));
    assert_eq!(decoded.string_to_int64.get("medium"), Some(&100));
    assert!((decoded.string_to_double.get("float_to_double").unwrap() - 1.5).abs() < 0.001);
    assert!((decoded.string_to_float.get("u8_to_float").unwrap() - 100.0).abs() < 0.001);
}

#[test]
fn repeated_messages_roundtrip() {
    use prost_protos::messages::repeated_messages::Outer;
    use protos::messages::repeated_messages::OuterBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = OuterBuilder::new(&mut scratch_writer);
    builder
        .name("container")
        .unwrap()
        .add_items(|inner| {
            inner.value("first")?.count(1)?;
            Ok(())
        })
        .unwrap()
        .add_items(|inner| {
            inner.value("second")?.count(2)?;
            Ok(())
        })
        .unwrap()
        .add_items(|inner| {
            inner.value("third")?.count(3)?;
            Ok(())
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = Outer::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "container");
    assert_eq!(decoded.items.len(), 3);
    assert_eq!(decoded.items[0].value, "first");
    assert_eq!(decoded.items[0].count, 1);
    assert_eq!(decoded.items[1].value, "second");
    assert_eq!(decoded.items[1].count, 2);
    assert_eq!(decoded.items[2].value, "third");
    assert_eq!(decoded.items[2].count, 3);
}

#[test]
fn empty_message_roundtrip() {
    use prost_protos::messages::empty_message::ContainsEmpty;
    use protos::messages::empty_message::ContainsEmptyBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = ContainsEmptyBuilder::new(&mut scratch_writer);
    builder.name("test").unwrap().empty(|_| Ok(())).unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = ContainsEmpty::decode(output.as_slice()).unwrap();

    assert_eq!(decoded.name, "test");
    assert!(decoded.empty.is_some());
}

#[test]
fn proto2_defaults_roundtrip() {
    use prost_protos::edge_cases::proto2_defaults::WithDefaults;
    use protos::edge_cases::proto2_defaults::WithDefaultsBuilder;

    let scratch_buf = Vec::with_capacity(1024);
    let mut scratch_writer = ScratchWriter::new(scratch_buf);

    let mut builder = WithDefaultsBuilder::new(&mut scratch_writer);
    builder
        .name("custom_name")
        .unwrap()
        .count(100)
        .unwrap()
        .enabled(false)
        .unwrap()
        .rate(2.5)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = WithDefaults::decode(output.as_slice()).unwrap();

    // Proto2 fields are optional, so prost wraps them in Option
    assert_eq!(decoded.name(), "custom_name");
    assert_eq!(decoded.count(), 100);
    assert!(!decoded.enabled());
    assert!((decoded.rate() - 2.5).abs() < 0.001);
}

/// Ten-byte varint encoding of `-1`, as used for negative `int32`/enum values.
const NEG_ONE_VARINT: [u8; 10] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01];

#[test]
fn repeated_enum_packed_roundtrip() {
    use prost_protos::enums::repeated_enum::RepeatedEnums;
    use protos::enums::repeated_enum::{Color, RepeatedEnumsBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = RepeatedEnumsBuilder::new(&mut scratch_writer);
    builder
        .packed_colors(|rb| rb.add_many([Color::RED, Color::BLUE, Color::NEGATIVE]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    // Proto3 packs repeated enums by default: a single length-delimited record for field 1.
    let mut expected = vec![0x0A, 13, 0x01, 0xAC, 0x02];
    expected.extend_from_slice(&NEG_ONE_VARINT);
    assert_eq!(output, expected);

    let decoded = RepeatedEnums::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.packed_colors, vec![1, 300, -1]);
}

#[test]
fn repeated_enum_unpacked_roundtrip() {
    use prost_protos::enums::repeated_enum::RepeatedEnums;
    use protos::enums::repeated_enum::{Color, RepeatedEnumsBuilder};

    let colors = vec![Color::GREEN, Color::NEGATIVE];

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = RepeatedEnumsBuilder::new(&mut scratch_writer);
    builder
        // Values can be passed by reference, too.
        .unpacked_colors(|rb| rb.add_many(&colors))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    // `[packed = false]`: one varint record (tag 0x10) per value.
    let mut expected = vec![0x10, 0x02, 0x10];
    expected.extend_from_slice(&NEG_ONE_VARINT);
    assert_eq!(output, expected);

    let decoded = RepeatedEnums::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.unpacked_colors, vec![2, -1]);
}

#[test]
fn enum_mixed_fields_roundtrip() {
    use prost_protos::enums::repeated_enum::{RepeatedEnums, repeated_enums::Choice};
    use protos::enums::repeated_enum::{Color, RepeatedEnumsBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = RepeatedEnumsBuilder::new(&mut scratch_writer);
    builder
        .packed_colors(|rb| {
            rb.add(Color::GREEN)?;
            rb.add(&Color::RED)
        })
        .unwrap()
        .unpacked_colors(|rb| rb.add_many_mapped([1, 300], |v: i32| Color::try_from(v).unwrap()))
        .unwrap()
        .single_color(Color::NEGATIVE)
        .unwrap()
        .choice(|c| c.choice_color(Color::BLUE))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = RepeatedEnums::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.packed_colors, vec![2, 1]);
    assert_eq!(decoded.unpacked_colors, vec![1, 300]);
    assert_eq!(decoded.single_color, -1);
    assert_eq!(decoded.choice, Some(Choice::ChoiceColor(300)));
}

#[test]
fn repeated_nested_enum_roundtrip() {
    use prost_protos::enums::repeated_enum::NestedEnumHolder;
    use protos::enums::repeated_enum::{NestedEnumHolderBuilder, nested_enum_holder::Shape};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = NestedEnumHolderBuilder::new(&mut scratch_writer);
    builder
        .shapes(|rb| rb.add_many([Shape::SQUARE, Shape::CIRCLE]))
        .unwrap()
        .single_shape(Shape::CIRCLE)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = NestedEnumHolder::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.shapes, vec![2, 1]);
    assert_eq!(decoded.single_shape, 1);
}

#[test]
fn proto2_repeated_enum_roundtrip() {
    use prost_protos::enums::repeated_enum_proto2::Proto2RepeatedEnums;
    use protos::enums::repeated_enum_proto2::{Level, Proto2RepeatedEnumsBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = Proto2RepeatedEnumsBuilder::new(&mut scratch_writer);
    builder
        .levels(|rb| rb.add_many([Level::HIGH, Level::BELOW_ZERO]))
        .unwrap()
        .packed_levels(|rb| rb.add_many([Level::LOW, Level::HIGH]))
        .unwrap()
        .single_level(Level::BELOW_ZERO)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    // Proto2 repeated enums are unpacked by default (tag 0x08 per value); `[packed = true]` yields a
    // single length-delimited record for field 2 (tag 0x12).
    let mut expected = vec![0x08, 0x02, 0x08];
    expected.extend_from_slice(&[0xFB, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]);
    expected.extend_from_slice(&[0x12, 0x02, 0x01, 0x02]);
    expected.extend_from_slice(&[
        0x18, 0xFB, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01,
    ]);
    assert_eq!(output, expected);

    let decoded = Proto2RepeatedEnums::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.levels, vec![2, -5]);
    assert_eq!(decoded.packed_levels, vec![1, 2]);
    assert_eq!(decoded.single_level, Some(-5));
}

#[test]
fn map_enum_values_roundtrip() {
    use prost_protos::maps::map_enum::MapEnums;
    use protos::maps::map_enum::{Kind, MapEnumsBuilder, map_enums::Inner};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = MapEnumsBuilder::new(&mut scratch_writer);
    builder
        .by_name(|m| m.write_entry("a", Kind::ALPHA))
        .unwrap();
    builder
        .by_name(|m| m.write_entry("minus", Kind::MINUS))
        .unwrap();
    builder
        .by_name(|m| m.write_entry("b", &Kind::BETA))
        .unwrap();
    builder.by_id(|m| m.write_entry(1, Kind::ALPHA)).unwrap();
    builder.by_id(|m| m.write_entry(-3, Kind::MINUS)).unwrap();
    builder
        .nested_by_name(|m| m.write_entry("one", Inner::INNER_ONE))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapEnums::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.by_name.len(), 3);
    assert_eq!(decoded.by_name.get("a"), Some(&1));
    assert_eq!(decoded.by_name.get("minus"), Some(&-7));
    assert_eq!(decoded.by_name.get("b"), Some(&2));
    assert_eq!(decoded.by_id.len(), 2);
    assert_eq!(decoded.by_id.get(&1), Some(&1));
    assert_eq!(decoded.by_id.get(&-3), Some(&-7));
    assert_eq!(decoded.nested_by_name.get("one"), Some(&1));
}

#[test]
// The prost-generated fields carry `#[deprecated]` from the proto options.
#[allow(deprecated)]
fn field_option_lists_proto2_packing() {
    use prost_protos::edge_cases::field_option_lists::OptionLists;
    use protos::edge_cases::field_option_lists::{Mode, OptionListsBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = OptionListsBuilder::new(&mut scratch_writer);
    builder
        .a(|rb| rb.add_many([1, 2]))
        .unwrap()
        .b(|rb| rb.add_many([1, 2]))
        .unwrap()
        .c(|rb| rb.add_many([-1, 1]))
        .unwrap()
        .d(|rb| rb.add(3))
        .unwrap()
        .e("hi")
        .unwrap()
        .f(|rb| rb.add_many([Mode::MODE_B, Mode::MODE_A]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    // Wire type 0 (varint) per element means unpacked; wire type 2 (length-delimited) means packed.
    let expected = [
        0x08, 0x01, 0x08, 0x02, // a: `[deprecated = true, packed = false]` -> unpacked
        0x12, 0x02, 0x01, 0x02, // b: `[packed = true, deprecated = true]` -> packed
        0x1A, 0x02, 0x01, 0x02, // c: `[json_name = "c],x", packed = true]` -> packed (zigzag)
        0x20, 0x03, // d: no `packed` option -> proto2 default, unpacked
        0x2A, 0x02, b'h', b'i', // e: string
        0x32, 0x02, 0x01, 0x00, // f: `[deprecated = true, packed = true]` -> packed enum
    ];
    assert_eq!(output, expected);

    let decoded = OptionLists::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.a, vec![1, 2]);
    assert_eq!(decoded.b, vec![1, 2]);
    assert_eq!(decoded.c, vec![-1, 1]);
    assert_eq!(decoded.d, vec![3]);
    assert_eq!(decoded.e.as_deref(), Some("hi"));
    assert_eq!(decoded.f, vec![1, 0]);
}

#[test]
// The prost-generated fields carry `#[deprecated]` from the proto options.
#[allow(deprecated)]
fn field_option_lists_proto3_packing() {
    use prost_protos::edge_cases::field_option_lists_proto3::OptionLists3;
    use protos::edge_cases::field_option_lists_proto3::OptionLists3Builder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = OptionLists3Builder::new(&mut scratch_writer);
    builder
        .a(|rb| rb.add_many([1, 2]))
        .unwrap()
        .b(|rb| rb.add_many([1, 2]))
        .unwrap()
        .c(|rb| rb.add_many([3, 4]))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = [
        0x08, 0x01, 0x08, 0x02, // a: `[deprecated = true, packed = false]` -> unpacked
        0x12, 0x02, 0x01, 0x02, // b: `[packed = true, deprecated = true]` -> packed
        0x1A, 0x02, 0x03, 0x04, // c: no `packed` option -> proto3 default, packed
    ];
    assert_eq!(output, expected);

    let decoded = OptionLists3::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.a, vec![1, 2]);
    assert_eq!(decoded.b, vec![1, 2]);
    assert_eq!(decoded.c, vec![3, 4]);
}

#[test]
fn mixed_syntax_package_proto3_packing() {
    use prost_protos::packing::mixed_syntax::{Proto3Values, proto3_values};
    use protos::packing::mixed_syntax::Proto3ValuesBuilder;
    use protos::packing::mixed_syntax::proto3_values::NestedBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = Proto3ValuesBuilder::new(&mut scratch_writer);
    builder
        .values(|rb| rb.add_many([1, 2]))
        .unwrap()
        .explicit_unpacked(|rb| rb.add_many([3, 4]))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = [
        0x0A, 0x02, 0x01, 0x02, // values: no `packed` option -> proto3 default, packed (LEN)
        0x10, 0x03, 0x10, 0x04, // explicit_unpacked: `[packed = false]` -> unpacked (VARINT)
    ];
    assert_eq!(output, expected);
    let decoded = Proto3Values::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.values, vec![1, 2]);
    assert_eq!(decoded.explicit_unpacked, vec![3, 4]);

    // The nested message is never referenced by a field, but still gets proto3 defaults.
    let mut builder = NestedBuilder::new(&mut scratch_writer);
    builder.values(|rb| rb.add_many([5, 6])).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x0A, 0x02, 0x05, 0x06]);
    let decoded = proto3_values::Nested::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.values, vec![5, 6]);
}

#[test]
fn mixed_syntax_package_proto2_packing() {
    use prost_protos::packing::mixed_syntax::{Proto2Values, proto2_values};
    use protos::packing::mixed_syntax::Proto2ValuesBuilder;
    use protos::packing::mixed_syntax::proto2_values::NestedBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = Proto2ValuesBuilder::new(&mut scratch_writer);
    builder
        .values(|rb| rb.add_many([1, 2]))
        .unwrap()
        .explicit_packed(|rb| rb.add_many([3, 4]))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = [
        0x08, 0x01, 0x08,
        0x02, // values: no `packed` option -> proto2 default, unpacked (VARINT)
        0x12, 0x02, 0x03, 0x04, // explicit_packed: `[packed = true]` -> packed (LEN)
    ];
    assert_eq!(output, expected);
    let decoded = Proto2Values::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.values, vec![1, 2]);
    assert_eq!(decoded.explicit_packed, vec![3, 4]);

    let mut builder = NestedBuilder::new(&mut scratch_writer);
    builder.values(|rb| rb.add_many([5, 6])).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x08, 0x05, 0x08, 0x06]);
    let decoded = proto2_values::Nested::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.values, vec![5, 6]);
}

#[test]
fn map_value_nested_message_proto3_packing() {
    use prost_protos::packing::map_value_nested::Holder;
    use protos::packing::map_value_nested::HolderBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = HolderBuilder::new(&mut scratch_writer);
    builder
        .by_name(|m| {
            m.write_entry("k", |value| {
                value.nums(|rb| rb.add_many([1, 2]))?;
                Ok(())
            })
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = [
        0x0A, 0x09, // by_name entry (LEN, 9 bytes)
        0x0A, 0x01, b'k', // key
        0x12, 0x04, // value message (LEN, 4 bytes)
        0x0A, 0x02, 0x01, 0x02, // nums: proto3 default, packed (LEN)
    ];
    assert_eq!(output, expected);
    let decoded = Holder::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.by_name["k"].nums, vec![1, 2]);
}

#[test]
fn enum_alias_roundtrip() {
    use prost_protos::enums::enum_alias::{Job as ProstJob, Phase as ProstPhase};
    use protos::enums::enum_alias::{JobBuilder, Phase, job::Kind};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = JobBuilder::new(&mut scratch_writer);
    builder
        // Aliases are associated constants equal to the first variant for their number.
        .phase(Phase::PHASE_RUNNING)
        .unwrap()
        .history(|rb| {
            rb.add(Phase::PHASE_STARTED)?;
            rb.add_many([Phase::PHASE_FINISHED, Phase::PHASE_COMPLETE])
        })
        .unwrap()
        .by_name(|m| m.write_entry("done", Phase::PHASE_DONE))
        .unwrap()
        .kind(Kind::r#type)
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = ProstJob {
        phase: ProstPhase::Started as i32,
        history: vec![1, 2, 2],
        by_name: [("done".to_string(), 2)].into_iter().collect(),
        kind: 1,
    };
    assert_eq!(output, expected.encode_to_vec());
}

#[test]
fn enum_alias_conversions() {
    use std::collections::HashSet;

    use piecemeal::UnknownEnumValue;
    use protos::enums::enum_alias::{Phase, job::Kind};

    assert_eq!(Phase::PHASE_RUNNING, Phase::PHASE_STARTED);
    assert_eq!(Phase::PHASE_COMPLETE, Phase::PHASE_DONE);
    assert_eq!(Kind::KIND_NONE, Kind::KIND_DEFAULT);
    assert_eq!(Kind::default(), Kind::KIND_DEFAULT);

    // Numbers convert to the (first) variant for that number; unknown numbers are an error, not a silent default.
    assert_eq!(Phase::try_from(1), Ok(Phase::PHASE_STARTED));
    assert_eq!(Phase::try_from(2), Ok(Phase::PHASE_DONE));
    assert_eq!(Phase::try_from(3), Err(UnknownEnumValue(3)));
    assert_eq!(i32::from(Phase::PHASE_RUNNING), 1);
    assert_eq!(Phase::PHASE_DONE as i32, 2);

    // `as_str_name` returns the first name for a number, and `from_str_name` accepts every name, including aliases.
    assert_eq!(Phase::PHASE_RUNNING.as_str_name(), "PHASE_STARTED");
    assert_eq!(Kind::r#type.as_str_name(), "type");
    assert_eq!(
        Phase::from_str_name("PHASE_RUNNING"),
        Some(Phase::PHASE_STARTED)
    );
    assert_eq!(
        Phase::from_str_name("PHASE_FINISHED"),
        Some(Phase::PHASE_DONE)
    );
    assert_eq!(Kind::from_str_name("type"), Some(Kind::r#type));
    assert_eq!(Kind::from_str_name("type_"), None);
    assert_eq!(Phase::from_str_name("phase_started"), None);

    // The derives make the enums usable as map/set keys.
    let set: HashSet<Phase> = [
        Phase::PHASE_STARTED,
        Phase::PHASE_RUNNING,
        Phase::PHASE_DONE,
    ]
    .into_iter()
    .collect();
    assert_eq!(set.len(), 2);
    assert_eq!(size_of::<Phase>(), size_of::<i32>());
}

#[test]
fn packed_repeated_matches_prost_canonical_encoding() {
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        // Mixed `add`, `add_many`, and `add_many_mapped` calls all go into one packed record.
        .int32_values(|rb| {
            rb.add(1)?;
            rb.add_many([2, -3])?;
            rb.add_many(Vec::<i32>::new())?;
            rb.add(4)?;
            rb.add_many_mapped([5u8, 6], i32::from)
        })
        .unwrap()
        // Strings and bytes aren't packable, so each value is its own field, as before. (Fields are written in
        // field-number order, as prost does, so the output can be compared byte-for-byte.)
        .string_values(|rb| {
            rb.add("a")?;
            rb.add_many(["b", "c"])
        })
        .unwrap()
        .double_values(|rb| {
            rb.add_many([1.5, 2.5])?;
            rb.add(3.5)
        })
        .unwrap()
        // Empty packed fields are omitted entirely: no tag, no zero length.
        .uint32_values(|_| Ok(()))
        .unwrap()
        .sint64_values(|rb| {
            rb.add_many([-1i64, 1])?;
            rb.add(i64::MIN)
        })
        .unwrap()
        .fixed32_values(|rb| {
            rb.add(7u32)?;
            rb.add(8u32)
        })
        .unwrap()
        .bool_values(|rb| {
            rb.add(true)?;
            rb.add_many([false, true])
        })
        .unwrap()
        .uint64_values(|rb| rb.add_many(std::iter::empty::<u64>()))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = RepeatedScalars {
        int32_values: vec![1, 2, -3, 4, 5, 6],
        sint64_values: vec![-1, 1, i64::MIN],
        fixed32_values: vec![7, 8],
        double_values: vec![1.5, 2.5, 3.5],
        bool_values: vec![true, false, true],
        string_values: vec!["a".into(), "b".into(), "c".into()],
        ..Default::default()
    };
    assert_eq!(output, expected.encode_to_vec());
}

#[test]
fn packed_repeated_split_across_calls_still_decodes() {
    use prost_protos::repeated::repeated_scalars::RepeatedScalars;
    use protos::repeated::repeated_scalars::RepeatedScalarsBuilder;

    // Each call to the field method opens its own packed record; decoders concatenate them.
    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = RepeatedScalarsBuilder::new(&mut scratch_writer);
    builder
        .int32_values(|rb| rb.add_many([1, 2]))
        .unwrap()
        .int32_values(|rb| rb.add(3))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x0a, 0x02, 0x01, 0x02, 0x0a, 0x01, 0x03]);

    let decoded = RepeatedScalars::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.int32_values, vec![1, 2, 3]);
}

#[test]
// The prost-generated fields carry `#[deprecated]` from the proto options.
#[allow(deprecated)]
fn unpacked_repeated_matches_prost_encoding() {
    use prost_protos::edge_cases::field_option_lists::OptionLists;
    use protos::edge_cases::field_option_lists::OptionListsBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = OptionListsBuilder::new(&mut scratch_writer);
    builder
        // `a` is explicitly unpacked, and `d` is unpacked by the proto2 default: each value is its own field.
        .a(|rb| {
            rb.add(1)?;
            rb.add_many([2, 3])?;
            rb.add_many(Vec::<i32>::new())
        })
        .unwrap()
        .d(|_| Ok(()))
        .unwrap()
        // `b` is packed, so mixed calls share one record.
        .b(|rb| {
            rb.add_many([4, 5])?;
            rb.add(6)
        })
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let expected = OptionLists {
        a: vec![1, 2, 3],
        b: vec![4, 5, 6],
        ..Default::default()
    };
    assert_eq!(output, expected.encode_to_vec());
}

#[test]
fn map_closure_writes_entries_and_rolls_back_on_error() {
    use prost_protos::maps::map_scalar_scalar::MapKeyScalar;
    use protos::maps::map_scalar_scalar::MapKeyScalarBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = MapKeyScalarBuilder::new(&mut scratch_writer);
    builder
        .string_to_string(|m| {
            m.write_entry("a", "1")?;
            m.write_entry("b", "2")
        })
        .unwrap();
    // Every entry written by a failing closure is rolled back, not just the last one.
    let Err(err) = builder.string_to_string(|m| {
        m.write_entry("c", "3")?;
        m.write_entry("d", "4")?;
        Err(std::io::Error::other("boom"))
    }) else {
        panic!("closure error should be returned");
    };
    assert_eq!(err.to_string(), "boom");
    builder
        .string_to_string(|m| m.write_entry("e", "5"))
        .unwrap();

    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = MapKeyScalar::decode(output.as_slice()).unwrap();
    let mut keys: Vec<_> = decoded.string_to_string.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["a", "b", "e"]);
}

/// Regression tests for `ScratchWriter` state after errors, dropped builders, and failed `finish` calls.
mod scratch_writer_reuse {
    use std::io;

    use piecemeal::ScratchWriter;
    use prost::Message;

    use crate::prost_protos::messages::nested_messages::{
        Outer,
        outer::{Middle, middle::Inner},
    };
    use crate::protos::messages::nested_messages::OuterBuilder;

    fn expected_outer() -> Outer {
        Outer {
            middle: Some(Middle {
                inner: Some(Inner {
                    value: "inner_value".to_string(),
                    count: 42,
                }),
                label: "middle".to_string(),
            }),
            name: "outer".to_string(),
        }
    }

    fn build_outer(builder: &mut OuterBuilder<'_, Vec<u8>>) {
        builder
            .middle(|middle| {
                middle
                    .inner(|inner| {
                        inner.value("inner_value")?.count(42)?;
                        Ok(())
                    })?
                    .label("middle")?;
                Ok(())
            })
            .unwrap()
            .name("outer")
            .unwrap();
    }

    fn encode_outer(scratch: &mut ScratchWriter<Vec<u8>>) -> Vec<u8> {
        let mut builder = OuterBuilder::new(scratch);
        build_outer(&mut builder);
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        output
    }

    /// An output that fails after accepting a fixed number of write calls.
    struct FailingWriter {
        remaining_ok: usize,
    }

    impl io::Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.remaining_ok == 0 {
                return Err(io::Error::other("injected failure"));
            }
            self.remaining_ok -= 1;
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn baseline_matches_prost() {
        let mut scratch = ScratchWriter::new(Vec::new());
        assert_eq!(encode_outer(&mut scratch), expected_outer().encode_to_vec());
    }

    #[test]
    fn nested_error_rolls_back_field_then_message_continues() {
        let mut scratch = ScratchWriter::new(Vec::new());
        let mut builder = OuterBuilder::new(&mut scratch);

        // The error occurs two levels deep, after some bytes (and the field tags) have already been written.
        let err = builder
            .middle(|middle| {
                middle.label("partial")?.inner(|inner| {
                    inner.value("partial")?;
                    Err(io::Error::other("nested failure"))
                })?;
                Ok(())
            })
            .expect_err("nested error should propagate");
        assert_eq!(err.to_string(), "nested failure");

        // Keep building the same message: the failed `middle` field must have left no trace.
        build_outer(&mut builder);
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        assert_eq!(output, expected_outer().encode_to_vec());
        assert_eq!(Outer::decode(output.as_slice()).unwrap(), expected_outer());

        // And the scratch writer is reusable for the next message.
        assert_eq!(encode_outer(&mut scratch), expected_outer().encode_to_vec());
    }

    #[test]
    fn nested_error_then_reuse_after_abandoning_builder() {
        let mut scratch = ScratchWriter::new(Vec::new());
        {
            let mut builder = OuterBuilder::new(&mut scratch);
            builder.name("abandoned").unwrap();
            let result = builder.middle(|middle| {
                middle.label("partial")?;
                Err(io::Error::other("nested failure"))
            });
            assert!(result.is_err());
        }

        assert_eq!(encode_outer(&mut scratch), expected_outer().encode_to_vec());
    }

    #[test]
    fn caught_nested_error_keeps_enclosing_message_valid() {
        let mut scratch = ScratchWriter::new(Vec::new());
        let mut builder = OuterBuilder::new(&mut scratch);
        builder
            .middle(|middle| {
                // The user handles the inner failure and continues building `middle`.
                let result = middle.inner(|inner| {
                    inner.value("discarded")?;
                    Err(io::Error::other("nested failure"))
                });
                assert!(result.is_err());
                middle
                    .inner(|inner| {
                        inner.value("inner_value")?.count(42)?;
                        Ok(())
                    })?
                    .label("middle")?;
                Ok(())
            })
            .unwrap()
            .name("outer")
            .unwrap();

        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        assert_eq!(output, expected_outer().encode_to_vec());
    }

    #[test]
    fn map_message_entry_error_rolls_back_entry() {
        use crate::prost_protos::maps::map_scalar_message::{InnerMessage, MapKeyMessage};
        use crate::protos::maps::map_scalar_message::MapKeyMessageBuilder;

        let mut scratch = ScratchWriter::new(Vec::new());
        let mut builder = MapKeyMessageBuilder::new(&mut scratch);
        let result = builder.string_to_message(|m| {
            m.write_entry("bad", |inner| {
                inner.name("partial")?;
                Err(io::Error::other("entry failure"))
            })
        });
        assert!(result.is_err());
        builder
            .string_to_message(|m| {
                m.write_entry("good", |inner| {
                    inner.name("ok")?.value(1)?;
                    Ok(())
                })
            })
            .unwrap();

        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let expected = MapKeyMessage {
            string_to_message: [(
                "good".to_string(),
                InnerMessage {
                    name: "ok".to_string(),
                    value: 1,
                },
            )]
            .into_iter()
            .collect(),
        };
        assert_eq!(output, expected.encode_to_vec());
    }

    #[test]
    fn oneof_message_error_rolls_back_variant() {
        use crate::prost_protos::oneofs::basic_oneof::MessageWithOneof;
        use crate::protos::oneofs::basic_oneof::MessageWithOneofBuilder;

        let mut scratch = ScratchWriter::new(Vec::new());
        let mut builder = MessageWithOneofBuilder::new(&mut scratch);
        let result = builder.payload(|p| {
            p.message_value(|m| {
                m.value("partial")?;
                Err(io::Error::other("variant failure"))
            })
        });
        assert!(result.is_err());
        builder.name("test").unwrap();

        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let expected = MessageWithOneof {
            name: "test".to_string(),
            ..Default::default()
        };
        assert_eq!(output, expected.encode_to_vec());
    }

    #[test]
    fn dropped_builder_does_not_leak_into_next_message() {
        let mut scratch = ScratchWriter::new(Vec::new());
        {
            let mut builder = OuterBuilder::new(&mut scratch);
            builder
                .name("stale")
                .unwrap()
                .middle(|middle| {
                    middle.label("stale")?;
                    Ok(())
                })
                .unwrap();
            // Dropped without calling `finish`.
        }

        assert_eq!(encode_outer(&mut scratch), expected_outer().encode_to_vec());
    }

    #[test]
    fn failed_finish_then_reuse() {
        let expected = expected_outer().encode_to_vec();

        // Fail at a range of points while writing the output, covering failures before, between, and after length
        // markers, for both plain and length-delimited output.
        for remaining_ok in 0..expected.len() {
            for delimited in [false, true] {
                let mut scratch = ScratchWriter::new(Vec::new());
                let mut builder = OuterBuilder::new(&mut scratch);
                build_outer(&mut builder);

                let mut failing = FailingWriter { remaining_ok };
                let result = if delimited {
                    builder.finish_length_delimited(&mut failing)
                } else {
                    builder.finish(&mut failing)
                };
                if remaining_ok == 0 {
                    assert!(result.is_err());
                }

                assert_eq!(encode_outer(&mut scratch), expected);

                let mut builder = OuterBuilder::new(&mut scratch);
                build_outer(&mut builder);
                let mut output = Vec::new();
                builder.finish_length_delimited(&mut output).unwrap();
                assert_eq!(output, expected_outer().encode_length_delimited_to_vec());
            }
        }
    }

    #[test]
    fn failed_repeated_and_oneof_closures_are_rolled_back() {
        use crate::prost_protos::edge_cases::field_option_lists::OptionLists;
        use crate::prost_protos::oneofs::same_name_oneofs::{First, first::Payload};
        use crate::protos::edge_cases::field_option_lists::OptionListsBuilder;
        use crate::protos::oneofs::same_name_oneofs::FirstBuilder;

        let mut scratch = ScratchWriter::new(Vec::new());

        // Unpacked (`a`) and packed (`b`) repeated fields: a closure that fails after adding values leaves nothing
        // behind, and the builder keeps working.
        let mut builder = OptionListsBuilder::new(&mut scratch);
        let err = builder
            .a(|rb| {
                rb.add(1)?;
                Err(io::Error::other("boom"))
            })
            .map(|_| ())
            .unwrap_err();
        assert_eq!(err.to_string(), "boom");
        builder
            .b(|rb| {
                rb.add_many([1, 2])?;
                Err(io::Error::other("boom"))
            })
            .map(|_| ())
            .unwrap_err();
        builder.c(|rb| rb.add_many([5])).unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        let expected = OptionLists {
            c: vec![5],
            ..Default::default()
        };
        assert_eq!(output, expected.encode_to_vec());

        // A oneof closure that sets a variant and then fails leaves the oneof unset.
        let mut builder = FirstBuilder::new(&mut scratch);
        builder
            .payload(|p| {
                p.text("x")?;
                Err(io::Error::other("boom"))
            })
            .map(|_| ())
            .unwrap_err();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        assert!(output.is_empty());

        // ... and it can still be set afterwards.
        let mut builder = FirstBuilder::new(&mut scratch);
        builder
            .payload(|p| {
                p.text("x")?;
                Err(io::Error::other("boom"))
            })
            .map(|_| ())
            .unwrap_err();
        builder.payload(|p| p.number(3)).unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();
        let expected = First {
            payload: Some(Payload::Number(3)),
        };
        assert_eq!(output, expected.encode_to_vec());
    }
}

mod invalid_protos {
    use piecemeal_build::{ConfigBuilder, Error};
    use std::path::Path;

    /// Validates a proto file using protoc.
    fn validate_with_protoc(proto_file: &Path) -> Result<(), String> {
        let mut cmd = std::process::Command::new("protoc");
        cmd.arg("--proto_path=protos/invalid");
        cmd.arg("-o")
            .arg(if cfg!(windows) { "NUL" } else { "/dev/null" });
        cmd.arg(proto_file);

        let output = cmd
            .output()
            .expect("protoc must be installed and available in PATH");

        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).to_string())
        }
    }

    /// Helper to test an invalid proto that both protoc and piecemeal should reject.
    ///
    /// Returns the error produced by piecemeal so callers can check that it was rejected for the right reason.
    fn assert_both_reject(proto_name: &str) -> Error {
        let proto_path = Path::new("protos/invalid").join(proto_name);
        let temp_out = std::env::temp_dir().join(format!("piecemeal_invalid_{}", proto_name));
        std::fs::create_dir_all(&temp_out).unwrap();

        // protoc must reject
        let protoc_result = validate_with_protoc(&proto_path);
        assert!(
            protoc_result.is_err(),
            "protoc should reject {}, but it accepted it",
            proto_name
        );

        // piecemeal must also reject
        let piecemeal_result = ConfigBuilder::new()
            .input_files(&[proto_path.to_str().unwrap()])
            .output_dir(&temp_out)
            .include_paths(&["protos/invalid"])
            .compile();

        let _ = std::fs::remove_dir_all(&temp_out);

        piecemeal_result.err().unwrap_or_else(|| {
            panic!(
                "piecemeal should reject {}, but it accepted it (protoc error: {})",
                proto_name,
                protoc_result.unwrap_err()
            )
        })
    }

    #[test]
    fn import_self_rejected() {
        let err = assert_both_reject("import_self.proto");
        assert!(
            matches!(err, Error::ImportCycle { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn import_cycle_rejected() {
        let err = assert_both_reject("import_cycle_a.proto");
        assert!(
            matches!(err, Error::ImportCycle { ref cycle, .. } if cycle.len() == 3),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn undefined_type_rejected() {
        let _ = assert_both_reject("undefined_type.proto");
    }

    #[test]
    fn reserved_field_used_rejected() {
        let err = assert_both_reject("reserved_field_used.proto");
        assert!(
            matches!(err, Error::ReservedFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn duplicate_field_name_rejected() {
        let err = assert_both_reject("duplicate_field_name.proto");
        assert!(
            matches!(err, Error::DuplicateFieldName { ref message, ref name, .. } if message == "Container" && name == "value"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn duplicate_field_number_rejected() {
        let err = assert_both_reject("duplicate_field_number.proto");
        assert!(
            matches!(err, Error::DuplicateFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn map_float_key_rejected() {
        let err = assert_both_reject("map_float_key.proto");
        assert!(
            matches!(err, Error::InvalidField { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn map_double_key_rejected() {
        let err = assert_both_reject("map_double_key.proto");
        assert!(
            matches!(err, Error::InvalidField { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn map_bytes_key_rejected() {
        let err = assert_both_reject("map_bytes_key.proto");
        assert!(
            matches!(err, Error::InvalidField { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn duplicate_field_name_oneof_rejected() {
        let err = assert_both_reject("duplicate_field_name_oneof.proto");
        assert!(
            matches!(err, Error::DuplicateFieldName { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn duplicate_field_number_oneof_rejected() {
        let err = assert_both_reject("duplicate_field_number_oneof.proto");
        assert!(
            matches!(err, Error::DuplicateFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn nested_duplicate_field_number_rejected() {
        let err = assert_both_reject("nested_duplicate_field_number.proto");
        assert!(
            matches!(err, Error::DuplicateFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn field_number_zero_rejected() {
        let err = assert_both_reject("field_number_zero.proto");
        assert!(
            matches!(err, Error::InvalidFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn field_number_too_large_rejected() {
        let err = assert_both_reject("field_number_too_large.proto");
        assert!(
            matches!(err, Error::InvalidFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn field_number_implementation_reserved_rejected() {
        let err = assert_both_reject("field_number_implementation_reserved.proto");
        assert!(
            matches!(err, Error::InvalidFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn reserved_field_used_later_statement_rejected() {
        let err = assert_both_reject("reserved_field_used_later_statement.proto");
        assert!(
            matches!(err, Error::ReservedFieldNumber { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn reserved_field_name_used_later_statement_rejected() {
        let err = assert_both_reject("reserved_field_name_used_later_statement.proto");
        assert!(
            matches!(err, Error::ReservedFieldName { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn proto3_enum_no_zero_rejected() {
        let err = assert_both_reject("proto3_enum_no_zero.proto");
        assert!(
            matches!(err, Error::InvalidEnum { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn proto3_enum_zero_not_first_rejected() {
        let err = assert_both_reject("proto3_enum_zero_not_first.proto");
        assert!(
            matches!(err, Error::InvalidEnum { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn nested_proto3_enum_no_zero_rejected() {
        let err = assert_both_reject("nested_proto3_enum_no_zero.proto");
        assert!(
            matches!(err, Error::InvalidEnum { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn invalid_default_enum_rejected() {
        let err = assert_both_reject("invalid_default_enum.proto");
        assert!(
            matches!(err, Error::InvalidDefaultEnum { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn map_enum_value_no_zero_proto2_rejected() {
        let err = assert_both_reject("map_enum_value_no_zero_proto2.proto");
        assert!(
            matches!(err, Error::InvalidEnum { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn enum_alias_without_allow_alias_rejected() {
        let err = assert_both_reject("enum_alias_without_allow_alias.proto");
        assert!(
            matches!(err, Error::InvalidEnum { ref reason, .. } if reason.contains("allow_alias")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn enum_value_reserved_number_rejected() {
        let err = assert_both_reject("enum_value_reserved_number.proto");
        assert!(
            matches!(err, Error::InvalidEnum { ref enumeration, ref reason, .. }
                if enumeration == "Reserved" && reason.contains("reserved value 2147483647")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn enum_value_reserved_name_rejected() {
        let err = assert_both_reject("enum_value_reserved_name.proto");
        assert!(
            matches!(err, Error::InvalidEnum { ref reason, .. } if reason.contains("'RETIRED' is a reserved name")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn reserved_field_max_used_rejected() {
        let err = assert_both_reject("reserved_field_max_used.proto");
        assert!(
            matches!(
                err,
                Error::ReservedFieldNumber {
                    number: 536870911,
                    ..
                }
            ),
            "unexpected error: {err}"
        );
    }

    /// Compiles a proto under `protos/unsupported`, which protoc must accept, returning piecemeal's error.
    fn assert_unsupported(proto_name: &str) -> Error {
        let proto_path = Path::new("protos/unsupported").join(proto_name);
        let mut cmd = std::process::Command::new("protoc");
        cmd.arg("--proto_path=protos/unsupported")
            .arg("-o")
            .arg(if cfg!(windows) { "NUL" } else { "/dev/null" })
            .arg(&proto_path);
        let output = cmd
            .output()
            .expect("protoc must be installed and available in PATH");
        assert!(
            output.status.success(),
            "protoc should accept {proto_name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let temp_out = std::env::temp_dir().join(format!("piecemeal_unsupported_{proto_name}"));
        std::fs::create_dir_all(&temp_out).unwrap();
        let result = ConfigBuilder::new()
            .input_files(&[proto_path.to_str().unwrap()])
            .output_dir(&temp_out)
            .include_paths(&["protos/unsupported"])
            .compile();
        let _ = std::fs::remove_dir_all(&temp_out);
        result.expect_err("piecemeal should reject the unsupported feature")
    }

    #[test]
    fn editions_are_unsupported() {
        let err = assert_unsupported("edition_2023.proto");
        assert!(
            matches!(err, Error::Unsupported { line: 2, column: 1, ref message, .. }
                if message.contains("editions are not supported") && message.contains("\"2023\"")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn group_fields_are_unsupported() {
        let err = assert_unsupported("group_field.proto");
        assert!(
            matches!(err, Error::Unsupported { line: 8, column: 12, ref message, .. }
                if message.contains("group fields are not supported")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn group_fields_in_oneofs_are_unsupported() {
        let err = assert_unsupported("oneof_group_field.proto");
        assert!(
            matches!(err, Error::Unsupported { line: 9, column: 5, ref message, .. }
                if message.contains("group fields are not supported")),
            "unexpected error: {err}"
        );
    }
}

/// Tests for parts of the `.proto` grammar handled by the parser (see `protos/parser`).
mod parser_features {
    use super::*;

    use prost_protos::parser::features as pb;
    use protos::parser::features as pm;

    #[test]
    fn keyword_prefixed_types_and_qualified_names_roundtrip() {
        let mut scratch_writer = ScratchWriter::new(Vec::new());
        let mut builder = pm::AllFeaturesBuilder::new(&mut scratch_writer);
        builder
            .int32_thing(|t| {
                t.value(-7)?;
                Ok(())
            })
            .unwrap()
            .string_value(|v| {
                v.value("hello")?;
                Ok(())
            })
            .unwrap()
            .mapping(|m| {
                m.enabled(true)?;
                Ok(())
            })
            .unwrap()
            .by_name(|m| {
                m.write_entry("k", |v| {
                    v.value("v")?;
                    Ok(())
                })
            })
            .unwrap()
            .streamed(|s| {
                s.id(99)?;
                Ok(())
            })
            .unwrap()
            .spaced(|t| {
                t.value(3)?;
                Ok(())
            })
            .unwrap()
            .nested(|n| {
                n.note("note")?;
                Ok(())
            })
            .unwrap()
            .public_dep(|d| {
                d.value("dep")?;
                Ok(())
            })
            .unwrap()
            .choice(|c| {
                c.chosen_thing(|t| {
                    t.value(13)?;
                    Ok(())
                })
            })
            .unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let decoded = pb::AllFeatures::decode(output.as_slice()).unwrap();
        assert_eq!(decoded.int32_thing.unwrap().value, -7);
        assert_eq!(decoded.string_value.unwrap().value, "hello");
        assert!(decoded.mapping.unwrap().enabled);
        assert_eq!(decoded.by_name["k"].value, "v");
        assert_eq!(decoded.streamed.unwrap().id, 99);
        assert_eq!(decoded.spaced.unwrap().value, 3);
        assert_eq!(decoded.nested.unwrap().note, "note");
        assert_eq!(decoded.public_dep.unwrap().value, "dep");
        assert_eq!(
            decoded.choice,
            Some(pb::all_features::Choice::ChosenThing(pb::Int32Thing {
                value: 13
            }))
        );
    }

    #[test]
    // `NEGATIVE_HEX` is `[deprecated = true]`, which prost (since 0.14) turns into `#[deprecated]`.
    #[allow(deprecated)]
    fn signed_hex_and_octal_enum_values_roundtrip() {
        let values = [
            pm::Signed::ZERO,
            pm::Signed::NEGATIVE,
            pm::Signed::HEX,
            pm::Signed::NEGATIVE_HEX,
            pm::Signed::OCTAL,
            pm::Signed::MIN,
            pm::Signed::MAX,
        ];
        assert_eq!(
            values.map(|v| v as i32),
            [0, -1, 0x1F, -0x10, 0o17, i32::MIN, i32::MAX]
        );

        let mut scratch_writer = ScratchWriter::new(Vec::new());
        let mut builder = pm::AllFeaturesBuilder::new(&mut scratch_writer);
        builder
            .signed(pm::Signed::NEGATIVE_HEX)
            .unwrap()
            .signed_values(|r| r.add_many(values))
            .unwrap()
            .bounded(pm::Bounded::BOUNDED)
            .unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let decoded = pb::AllFeatures::decode(output.as_slice()).unwrap();
        assert_eq!(decoded.signed(), pb::Signed::NegativeHex);
        assert_eq!(
            decoded.signed_values,
            [
                pb::Signed::Zero,
                pb::Signed::Negative,
                pb::Signed::Hex,
                pb::Signed::NegativeHex,
                pb::Signed::Octal,
                pb::Signed::Min,
                pb::Signed::Max,
            ]
            .map(|v| v as i32)
        );
        assert_eq!(decoded.bounded(), pb::Bounded::Bounded);
    }

    #[test]
    fn public_import_through_definition_free_file_roundtrip() {
        use prost_protos::parser::uses_public as pb;
        use protos::parser::uses_public as pm;

        let mut scratch_writer = ScratchWriter::new(Vec::new());
        let mut builder = pm::UsesPublicBuilder::new(&mut scratch_writer);
        builder
            .dep(|d| {
                d.value("public")?;
                Ok(())
            })
            .unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let decoded = pb::UsesPublic::decode(output.as_slice()).unwrap();
        assert_eq!(decoded.dep.unwrap().value, "public");
    }

    #[test]
    fn proto2_extension_ranges_and_extend_blocks_roundtrip() {
        use prost_protos::parser::proto2_features as pb;
        use protos::parser::proto2_features as pm;

        let mut scratch_writer = ScratchWriter::new(Vec::new());
        let mut builder = pm::HolderBuilder::new(&mut scratch_writer);
        builder
            .value(|e| {
                e.name("name")?.count(2)?;
                Ok(())
            })
            .unwrap()
            .id(1)
            .unwrap();
        let mut output = Vec::new();
        builder.finish(&mut output).unwrap();

        let decoded = pb::Holder::decode(output.as_slice()).unwrap();
        assert_eq!(decoded.id, 1);
        let value = decoded.value.unwrap();
        assert_eq!(value.name(), "name");
        assert_eq!(value.count(), 2);
        // The defaults (with escapes and concatenated single- and double-quoted literals) are as protoc parsed them.
        let defaults = pb::Extendable::default();
        assert_eq!(defaults.name(), "it's \"quoted\" AAé");
        assert_eq!(defaults.count(), -16);
    }

    #[test]
    fn files_without_definitions_generate_no_code() {
        let out = std::path::Path::new(env!("OUT_DIR")).join("protos/piecemeal/parser");
        assert!(out.join("features.rs").exists());
        // `service_only.proto` has only a service, imports, and options; `reexport.proto` has only an `import public`
        // and an option.
        assert!(!out.join("service_only.rs").exists());
        assert!(!out.join("reexport.rs").exists());
        let mod_rs = std::fs::read_to_string(out.join("mod.rs")).unwrap();
        assert!(!mod_rs.contains("service_only"), "{mod_rs}");
        assert!(!mod_rs.contains("reexport"), "{mod_rs}");
    }
}

#[test]
fn generated_types_implement_debug() {
    use protos::oneofs::basic_oneof::{MessageWithOneof, MessageWithOneofBuilder};

    assert_eq!(format!("{:?}", MessageWithOneof), "MessageWithOneof");

    let mut scratch_writer = ScratchWriter::default();
    let mut builder = MessageWithOneofBuilder::new(&mut scratch_writer);
    builder.name("test").unwrap();
    assert_eq!(
        format!("{builder:?}"),
        "MessageWithOneofBuilder { writer: ScratchWriter { buffer_len: 6, total_len_bytes: 0, marker_count: 0 } }"
    );

    builder
        .payload(|p| {
            assert_eq!(
                format!("{p:?}"),
                "MessageWithOneofPayloadOneOfBuilder { writer: ScratchWriter { buffer_len: 6, \
                 total_len_bytes: 0, marker_count: 0 } }"
            );
            p.text_value("hello")
        })
        .unwrap();
}

#[test]
fn fields_named_like_builder_methods_are_escaped() {
    // Fields and oneofs named `new`, `finish`, or `finish_length_delimited` (and oneof members named `new`) get a
    // trailing underscore, so they don't collide with the methods every builder defines.
    use prost_protos::edge_cases::runtime_name_collisions as pb;
    use protos::edge_cases::runtime_name_collisions as pm;

    let mut scratch_writer = ScratchWriter::default();
    let mut builder = pm::BuilderMethodsBuilder::new(&mut scratch_writer);
    builder
        .new_(1)
        .unwrap()
        .finish_("done")
        .unwrap()
        .finish_length_delimited_(|r| r.add_many([2, 3]))
        .unwrap()
        .choice(|o| o.new_choice(4))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::BuilderMethods::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.new, 1);
    assert_eq!(decoded.finish, "done");
    assert_eq!(decoded.finish_length_delimited, [2, 3]);
    assert_eq!(
        decoded.choice,
        Some(pb::builder_methods::Choice::NewChoice(4))
    );

    let mut builder = pm::BuilderMethodOneofsBuilder::new(&mut scratch_writer);
    builder.finish_(|o| o.new_(5)).unwrap();
    let mut output = Vec::new();
    builder.finish_length_delimited(&mut output).unwrap();
    let decoded = pb::BuilderMethodOneofs::decode_length_delimited(output.as_slice()).unwrap();
    assert_eq!(
        decoded.finish,
        Some(pb::builder_method_oneofs::Finish::New(5))
    );
}

#[test]
fn uppercase_package_segments_are_snake_cased() {
    // The package `edge_cases.UpperCase.MixedCasePKG` is generated as the module
    // `edge_cases::upper_case::mixed_case_pkg`.
    use prost_protos::edge_cases::upper_case::mixed_case_pkg as pb;
    use protos::edge_cases::upper_case::mixed_case_pkg as pm;

    let mut scratch_writer = ScratchWriter::default();
    let mut builder = pm::ItemBuilder::new(&mut scratch_writer);
    builder
        .id(7)
        .unwrap()
        .inner(|i| i.name("inner").map(|_| ()))
        .unwrap()
        .kind(pm::Kind::KIND_ONE)
        .unwrap()
        .add_inners(|i| i.name("a").map(|_| ()))
        .unwrap()
        .add_inners(|i| i.name("b").map(|_| ()))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let inner = |name: &str| pb::item::Inner {
        name: name.to_string(),
    };
    let expected = pb::Item {
        id: 7,
        inner: Some(inner("inner")),
        kind: pb::Kind::One as i32,
        inners: vec![inner("a"), inner("b")],
    };
    assert_eq!(output, expected.encode_to_vec());
    // Nested types live in a snake_case submodule, too.
    let _: pm::item::Inner = pm::item::Inner;
}

#[test]
fn keyword_names_roundtrip() {
    // Every segment of the package `edge_cases.async.type.self.gen.try.match.crate.super` is a Rust keyword, so each
    // gets a trailing underscore as a module name. Messages, enums, fields, oneofs, and enum values named like keywords
    // are raw identifiers, except for `self`, `Self`, `super`, and `crate`, which get a trailing underscore.
    use prost_protos::edge_cases::keyword_package as pb;
    use protos::edge_cases::async_::type_::self_::gen_::try_::match_::crate_::super_ as pm;

    let mut scratch_writer = ScratchWriter::default();

    // Fields named like builder methods get a trailing underscore, but a repeated message field named `new` is
    // `add_new`, which doesn't collide with anything.
    let mut builder = pm::typeBuilder::new(&mut scratch_writer);
    builder
        .r#async(|a| a.r#type(1).map(|_| ()))
        .unwrap()
        .add_new(|a| a.r#type(2).map(|_| ()))
        .unwrap()
        .add_new(|a| a.r#type(3).map(|_| ()))
        .unwrap()
        .finish_(4)
        .unwrap()
        .reset_(5)
        .unwrap()
        .from_writer_(6)
        .unwrap()
        .into_writer_(7)
        .unwrap()
        .finish_length_delimited_(8)
        .unwrap()
        .r#while(pm::r#while::Self_)
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let a = |t| pb::Async { r#type: t };
    let expected_type = pb::Type {
        r#async: Some(a(1)),
        new: vec![a(2), a(3)],
        finish: 4,
        reset: 5,
        from_writer: 6,
        into_writer: 7,
        finish_length_delimited: 8,
        r#while: pb::While::Self_ as i32,
    };
    assert_eq!(output, expected_type.encode_to_vec());

    // `super` -> `crate` -> `match` -> `self`, through a oneof named `try`.
    let mut builder = pm::super_Builder::new(&mut scratch_writer);
    builder
        .crate_(|c| {
            c.value(|m| {
                m.self_(|s| {
                    s.self_(1)?.super_(2)?.crate_(3)?.r#try(4)?;
                    Ok(())
                })?
                .add_types(|t| t.finish_(9).map(|_| ()))?;
                Ok(())
            })?
            .r#try(|t| t.r#dyn(10))?;
            Ok(())
        })
        .unwrap()
        .whiles(|w| {
            w.add_many([
                pm::r#while::r#fn,
                pm::r#while::r#loop,
                pm::r#while::r#unsafe,
            ])
        })
        .unwrap()
        .r#dyn(|d| {
            d.value(|i| i.value(11).map(|_| ()))?
                .mode(pm::dyn_::r#mut::MUT_ONE)?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = pb::Super {
        crate_: Some(pb::Crate {
            value: Some(pb::Match {
                self_: Some(pb::Self_ {
                    self_: 1,
                    super_: 2,
                    crate_: 3,
                    r#try: 4,
                }),
                types: vec![pb::Type {
                    finish: 9,
                    ..Default::default()
                }],
            }),
            r#try: Some(pb::crate_::Try::Dyn(10)),
        }),
        whiles: vec![0, 1, 3],
        r#dyn: Some(pb::Dyn {
            value: Some(pb::r#dyn::Impl { value: 11 }),
            mode: pb::r#dyn::Mut::One as i32,
        }),
    };
    assert_eq!(output, expected.encode_to_vec());

    // The oneof member `loop` takes a message.
    let mut builder = pm::crate_Builder::new(&mut scratch_writer);
    builder
        .r#try(|t| t.r#loop(|m| m.add_types(|_| Ok(())).map(|_| ())))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let expected = pb::Crate {
        value: None,
        r#try: Some(pb::crate_::Try::Loop(pb::Match {
            self_: None,
            types: vec![pb::Type::default()],
        })),
    };
    assert_eq!(output, expected.encode_to_vec());

    // Messages named like primitive types get a trailing underscore, so they don't shadow the primitive; fields don't
    // need to.
    let mut builder = pm::i32_Builder::new(&mut scratch_writer);
    builder.i32(-1).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, pb::I32 { i32: -1 }.encode_to_vec());

    let mut builder = pm::genBuilder::new(&mut scratch_writer);
    builder.value(12).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, pb::Gen { value: 12 }.encode_to_vec());

    // Enum values keep their `.proto` names for string conversions.
    assert_eq!(pm::r#while::Self_.as_str_name(), "Self");
    assert_eq!(
        pm::r#while::from_str_name("loop"),
        Some(pm::r#while::r#loop)
    );
    assert_eq!(pm::r#while::try_from(3), Ok(pm::r#while::r#unsafe));
    let _: pm::r#gen = pm::r#gen;
}

#[test]
fn enum_values_named_like_generated_items() {
    // Enum values named `value` (the name of generated parameters), `as_str_name`, `from_str_name`, and `try_from`.
    use prost_protos::edge_cases::runtime_name_collisions as pb;
    use protos::edge_cases::runtime_name_collisions as pm;

    assert_eq!(i32::from(pm::Lowercase::value), 0);
    assert_eq!(
        <pm::Lowercase as TryFrom<i32>>::try_from(3),
        Ok(pm::Lowercase::try_from)
    );
    assert_eq!(pm::Lowercase::as_str_name.as_str_name(), "as_str_name");

    let mut scratch_writer = ScratchWriter::default();
    let mut builder = pm::UsesLowercaseBuilder::new(&mut scratch_writer);
    builder
        .lowercase(pm::Lowercase::from_str_name)
        .unwrap()
        .lowercases(|r| r.add_many([pm::Lowercase::value, pm::Lowercase::try_from]))
        .unwrap()
        .choice(|o| o.chosen(pm::Lowercase::as_str_name))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::UsesLowercase::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.lowercase, pb::Lowercase::FromStrName as i32);
    assert_eq!(decoded.lowercases, [0, 3]);
    assert_eq!(decoded.choice, Some(pb::uses_lowercase::Choice::Chosen(1)));
}

#[test]
fn enum_fields_accept_references_and_raw_values() {
    // Enum fields accept the enum, a reference to it, or a raw `i32` (e.g. a value of an open proto3 enum that has no
    // variant in the generated code), in singular, repeated, oneof, and map fields.
    use prost_protos::edge_cases::runtime_name_collisions as pb;
    use protos::edge_cases::runtime_name_collisions as pm;

    let mut scratch_writer = ScratchWriter::default();
    let mut builder = pm::UsesLowercaseBuilder::new(&mut scratch_writer);
    let raw: i32 = 42;
    builder
        .lowercase(raw)
        .unwrap()
        .lowercases(|r| {
            r.add(7)?;
            r.add(&pm::Lowercase::try_from)?;
            r.add_many([-1, 8])?;
            let values = vec![pm::Lowercase::value];
            r.add_many(values)
        })
        .unwrap()
        .choice(|o| o.chosen(&raw))
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::UsesLowercase::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.lowercase, 42);
    assert_eq!(decoded.lowercases, [7, 3, -1, 8, 0]);
    assert_eq!(decoded.choice, Some(pb::uses_lowercase::Choice::Chosen(42)));

    let mut builder = pm::EnumBuilder::new(&mut scratch_writer);
    let value = pm::Enumeration::ENUMERATION_TWO;
    builder
        .value(&value)
        .unwrap()
        .by_name(|m| {
            m.write_entry("raw", 99)?;
            m.write_entry("ref", &value)
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    let decoded = pb::Enum::decode(output.as_slice()).unwrap();
    assert_eq!(decoded.value, 2);
    assert_eq!(decoded.by_name["raw"], 99);
    assert_eq!(decoded.by_name["ref"], 2);
}

#[test]
fn builders_work_from_code_generic_over_scratch_buffer() {
    // Builder code can be factored into functions that are generic over the scratch buffer type, including for map
    // fields with message values, without requiring `S: 'static`; and finished messages can be written to a
    // `&mut dyn Write` directly.
    use std::io::{self, Write};

    use piecemeal::ScratchBuffer;
    use prost_protos::maps::map_scalar_message as pb;
    use protos::maps::map_scalar_message as pm;

    fn write_inner<S: ScratchBuffer>(
        b: &mut pm::InnerMessageBuilder<'_, S>,
        name: &str,
        value: i32,
    ) -> io::Result<()> {
        b.name(name)?.value(value)?;
        Ok(())
    }

    fn write_map<S: ScratchBuffer>(b: &mut pm::MapKeyMessageBuilder<'_, S>) -> io::Result<()> {
        let key = String::from("b");
        b.string_to_message(|m| {
            m.write_entry("a", |inner| write_inner(inner, "x", 1))?;
            m.write_entry(&key, |inner| write_inner(inner, "y", 2))
        })?;
        Ok(())
    }

    fn finish_to<S: ScratchBuffer>(
        b: pm::MapKeyMessageBuilder<'_, S>,
        out: &mut dyn Write,
        length_delimited: bool,
    ) -> io::Result<()> {
        if length_delimited {
            b.finish_length_delimited(out)
        } else {
            b.finish(out)
        }
    }

    fn check(decoded: pb::MapKeyMessage) {
        assert_eq!(decoded.string_to_message.len(), 2);
        assert_eq!(decoded.string_to_message["a"].name, "x");
        assert_eq!(decoded.string_to_message["a"].value, 1);
        assert_eq!(decoded.string_to_message["b"].name, "y");
        assert_eq!(decoded.string_to_message["b"].value, 2);
    }

    // A borrowed (so non-`'static`) scratch buffer, e.g. one owned by a pool.
    let mut pooled = Vec::with_capacity(256);
    let mut scratch_writer = ScratchWriter::new(&mut pooled);
    let mut builder = pm::MapKeyMessageBuilder::new(&mut scratch_writer);
    write_map(&mut builder).unwrap();
    let mut output = Vec::new();
    finish_to(builder, &mut output, false).unwrap();
    check(pb::MapKeyMessage::decode(output.as_slice()).unwrap());

    let mut builder = pm::MapKeyMessageBuilder::new(&mut scratch_writer);
    write_map(&mut builder).unwrap();
    let mut output = io::Cursor::new(Vec::new());
    finish_to(builder, &mut output, true).unwrap();
    check(pb::MapKeyMessage::decode_length_delimited(output.get_ref().as_slice()).unwrap());

    drop(scratch_writer);
    assert!(pooled.is_empty());
}

/// `.proto` comments are carried over into docs (escaped so that they can't become doctests, which `cargo test --doc`
/// would otherwise run for this crate), and setters for `required` and singular fields can be called any number of
/// times, writing the field each time.
#[test]
fn doc_comments_and_repeated_setter_calls_roundtrip() {
    use prost_protos::edge_cases::doc_comments::Documented;
    use protos::edge_cases::doc_comments::DocumentedBuilder;

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = DocumentedBuilder::new(&mut scratch_writer);
    builder
        .scalar(1)
        .unwrap()
        .scalar(2)
        .unwrap()
        .name("first")
        .unwrap()
        .name("second")
        .unwrap()
        .child(|child| {
            child.scalar(3)?;
            Ok(())
        })
        .unwrap()
        .child(|child| {
            child.name("child")?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();

    let decoded = Documented::decode(output.as_slice()).unwrap();
    // The last value of a scalar field wins...
    assert_eq!(decoded.scalar, Some(2));
    assert_eq!(decoded.name, "second");
    // ...and the values of a message field are merged.
    let child = decoded.child.unwrap();
    assert_eq!(child.scalar, Some(3));
    assert_eq!(child.name, "child");

    // Required fields aren't checked: a message without them is encoded anyway, and decoders that check for required
    // fields (unlike prost) reject it.
    let builder = DocumentedBuilder::new(&mut scratch_writer);
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert!(output.is_empty());
}

#[test]
fn lowercase_messages_with_nested_types() {
    use protos::edge_cases::lowercase_nested::{foo_, unionBuilder};

    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = unionBuilder::new(&mut scratch_writer);
    builder
        .r(|raw| {
            raw.a(1)?;
            Ok(())
        })
        .unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x0a, 0x02, 0x08, 0x01]);
    assert_eq!(foo_::kind::KIND_UNSPECIFIED as i32, 0);
}

#[test]
fn byte_order_mark() {
    let mut scratch_writer = ScratchWriter::new(Vec::new());
    let mut builder = protos::edge_cases::bom::WithBomBuilder::new(&mut scratch_writer);
    builder.a(1).unwrap();
    let mut output = Vec::new();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x08, 0x01]);
}
