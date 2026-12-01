//! Property-based differential tests against `prost`.
//!
//! These tests generate arbitrary `prost` structs (for the messages in `protos/property/`), encode the same values with
//! `piecemeal`, and check that:
//!
//! - `prost` decodes `piecemeal`'s bytes back into the original struct, even when `piecemeal` explicitly writes proto3
//!   fields holding their default values (which `prost` elides);
//! - when `piecemeal` is given exactly the fields that `prost` would write, the bytes are identical to `prost`'s
//!   `encode_to_vec` (with map entries whose key or value is a default removed first, as `prost` elides those within
//!   the entry, while `piecemeal` always writes both);
//! - a single `ScratchWriter`, reused across many messages -- some of which are aborted, or have parts discarded, by
//!   errors returned from closures at random points -- always produces the correct output for every message that is
//!   finished.
//!
//! Each test runs 256 cases by default; set `PROPTEST_CASES` to run more (or fewer). Failing inputs are persisted to
//! `proptest-regressions/` (which should be committed), and are replayed first on subsequent runs.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::io;

use piecemeal::{ScratchBuffer, ScratchWriter};
use proptest::collection::{btree_map, vec};
use proptest::option;
use proptest::prelude::*;
use prost::Message;

use crate::prost_protos::property as pb;
use crate::prost_protos::property_proto2 as pb2;
use crate::protos::property as pm;
use crate::protos::property_proto2 as pm2;

use pb::node::Choice;

// --- Strategies ------------------------------------------------------------------------------------------------------
//
// The strategies for whole messages are boxed: their (deeply nested) value trees otherwise overflow the stack of a test
// thread when generating recursive `Node`s in debug builds.

/// Integers biased towards the edges: zero, the limits, and small positive and negative (wrapping, for unsigned types)
/// values, besides uniformly random ones.
macro_rules! int {
    ($t:ty) => {
        prop_oneof![
            3 => any::<$t>(),
            1 => Just(0 as $t),
            1 => Just(<$t>::MIN),
            1 => Just(<$t>::MAX),
            2 => (0u16..400).prop_map(|v| v as $t),
            1 => (1u16..400).prop_map(|v| (v as $t).wrapping_neg()),
        ]
    };
}

/// Floats including zeroes of both signs, infinities, subnormals, and NaNs with arbitrary payloads.
macro_rules! float {
    ($t:ident, $bits:ty) => {
        prop_oneof![
            3 => any::<$t>(),
            2 => any::<$bits>().prop_map($t::from_bits),
            1 => Just(0.0),
            1 => Just(-0.0),
            1 => Just($t::NAN),
            1 => Just($t::INFINITY),
            1 => Just($t::NEG_INFINITY),
            1 => Just($t::from_bits(1)),
        ]
    };
}

fn string() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        4 => vec(any::<char>(), 1..8).prop_map(String::from_iter),
        // Long enough for the length prefix to take two bytes.
        1 => vec(any::<char>(), 100..140).prop_map(String::from_iter),
    ]
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        1 => Just(Vec::new()),
        4 => vec(any::<u8>(), 1..16),
        1 => vec(any::<u8>(), 120..140),
    ]
}

/// Values of the open enum `property.Color`: mostly known values (including a negative one), but also unknown ones.
fn color() -> impl Strategy<Value = i32> {
    prop_oneof![
        3 => prop::sample::select(vec![0, 1, 2, 300, -5]),
        1 => any::<i32>(),
    ]
}

/// Values of the closed enum `property_proto2.Kind`: only known values.
fn kind() -> impl Strategy<Value = i32> {
    prop::sample::select(vec![1, 2, -3])
}

fn scalars() -> BoxedStrategy<pb::Scalars> {
    (
        (
            int!(i32),
            int!(i64),
            int!(u32),
            int!(u64),
            int!(i32),
            int!(i64),
            any::<bool>(),
            int!(u32),
        ),
        (
            int!(u64),
            int!(i32),
            int!(i64),
            float!(f32, u32),
            float!(f64, u64),
            string(),
            bytes(),
            color(),
        ),
    )
        .prop_map(
            |((a1, a2, a3, a4, a5, a6, a7, a8), (b9, b10, b11, b12, b13, b14, b15, b16))| {
                pb::Scalars {
                    int32_field: a1,
                    int64_field: a2,
                    uint32_field: a3,
                    uint64_field: a4,
                    sint32_field: a5,
                    sint64_field: a6,
                    bool_field: a7,
                    fixed32_field: a8,
                    fixed64_field: b9,
                    sfixed32_field: b10,
                    sfixed64_field: b11,
                    float_field: b12,
                    double_field: b13,
                    string_field: b14,
                    bytes_field: b15,
                    enum_field: b16,
                }
            },
        )
        .boxed()
}

const MAX_ELEMENTS: usize = 6;

fn repeated() -> BoxedStrategy<pb::Repeated> {
    let n = 0..MAX_ELEMENTS;
    (
        (
            vec(int!(i32), n.clone()),
            vec(int!(i64), n.clone()),
            vec(int!(u32), n.clone()),
            vec(int!(u64), n.clone()),
            vec(int!(i32), n.clone()),
            vec(int!(i64), n.clone()),
            vec(any::<bool>(), n.clone()),
        ),
        (
            vec(int!(u32), n.clone()),
            vec(int!(u64), n.clone()),
            vec(int!(i32), n.clone()),
            vec(int!(i64), n.clone()),
            vec(float!(f32, u32), n.clone()),
            vec(float!(f64, u64), n.clone()),
            vec(color(), n.clone()),
        ),
        (
            vec(int!(i32), n.clone()),
            vec(int!(i64), n.clone()),
            vec(int!(u32), n.clone()),
            vec(float!(f64, u64), n.clone()),
            vec(any::<bool>(), n.clone()),
            vec(color(), n.clone()),
            vec(string(), n.clone()),
            vec(bytes(), n),
        ),
    )
        .prop_map(|(a, b, c)| pb::Repeated {
            int32_packed: a.0,
            int64_packed: a.1,
            uint32_packed: a.2,
            uint64_packed: a.3,
            sint32_packed: a.4,
            sint64_packed: a.5,
            bool_packed: a.6,
            fixed32_packed: b.0,
            fixed64_packed: b.1,
            sfixed32_packed: b.2,
            sfixed64_packed: b.3,
            float_packed: b.4,
            double_packed: b.5,
            enum_packed: b.6,
            int32_unpacked: c.0,
            sint64_unpacked: c.1,
            fixed32_unpacked: c.2,
            double_unpacked: c.3,
            bool_unpacked: c.4,
            enum_unpacked: c.5,
            string_values: c.6,
            bytes_values: c.7,
        })
        .boxed()
}

const MAX_ENTRIES: usize = 4;

fn maps() -> BoxedStrategy<pb::Maps> {
    let n = 0..MAX_ENTRIES;
    (
        (
            btree_map(int!(i32), string(), n.clone()),
            btree_map(int!(i64), int!(i64), n.clone()),
            btree_map(int!(u32), float!(f64, u64), n.clone()),
            btree_map(int!(u64), float!(f32, u32), n.clone()),
            btree_map(int!(i32), bytes(), n.clone()),
            btree_map(int!(i64), color(), n.clone()),
        ),
        (
            btree_map(int!(u32), any::<bool>(), n.clone()),
            btree_map(int!(u64), int!(u64), n.clone()),
            btree_map(int!(i32), int!(i32), n.clone()),
            btree_map(int!(i64), int!(u32), n.clone()),
            btree_map(any::<bool>(), int!(i64), n.clone()),
            btree_map(string(), int!(u32), n),
        ),
    )
        .prop_map(|(a, b)| pb::Maps {
            int32_string: a.0,
            int64_sint64: a.1,
            uint32_double: a.2,
            uint64_float: a.3,
            sint32_bytes: a.4,
            sint64_enum: a.5,
            fixed32_bool: b.0,
            fixed64_uint64: b.1,
            sfixed32_int32: b.2,
            sfixed64_fixed32: b.3,
            bool_sfixed64: b.4,
            string_uint32: b.5,
        })
        .boxed()
}

/// A `Node` without any nested `Node`s.
fn leaf_node() -> BoxedStrategy<pb::Node> {
    let choice = prop_oneof![
        int!(i32).prop_map(Choice::Number),
        string().prop_map(Choice::Text),
        color().prop_map(Choice::Color),
        bytes().prop_map(Choice::Data),
        float!(f64, u64).prop_map(Choice::Ratio),
        // An empty nested message.
        Just(Choice::Node(Box::default())),
    ];
    (
        option::of(scalars()),
        option::of(repeated()),
        option::of(maps()),
        option::of(choice),
        int!(i32),
    )
        .prop_map(|(scalars, repeated, maps, choice, trailer)| pb::Node {
            scalars,
            repeated,
            maps,
            choice,
            trailer,
            ..Default::default()
        })
        .boxed()
}

/// A `Node`, with `Node`s nested (as a singular field, repeated field, map value, and oneof member) to a bounded depth.
fn node() -> impl Strategy<Value = pb::Node> {
    leaf_node().prop_recursive(3, 24, 3, |inner| {
        (
            leaf_node(),
            option::of(inner.clone()),
            vec(inner.clone(), 0..3),
            btree_map(string(), inner.clone(), 0..3),
            option::weighted(0.3, inner),
        )
            .prop_map(|(mut node, child, children, named, choice)| {
                node.child = child.map(Box::new);
                node.children = children;
                node.named = named;
                if let Some(choice) = choice {
                    node.choice = Some(Choice::Node(Box::new(choice)));
                }
                node
            })
    })
}

/// A proto2 `Record`, with `Record`s nested to a bounded depth.
fn record() -> impl Strategy<Value = pb2::Record> {
    let leaf = (
        int!(i32),
        option::of(int!(i64)),
        option::of(string()),
        option::of(kind()),
        option::of(float!(f64, u64)),
        option::of(bytes()),
        vec(int!(u32), 0..MAX_ELEMENTS),
        vec(int!(i64), 0..MAX_ELEMENTS),
        vec(kind(), 0..MAX_ELEMENTS),
    )
        .prop_map(
            |(id, delta, label, kind, weight, payload, packed_values, unpacked_values, kinds)| {
                pb2::Record {
                    id,
                    delta,
                    label,
                    kind,
                    weight,
                    payload,
                    packed_values,
                    unpacked_values,
                    kinds,
                    next: None,
                    items: Vec::new(),
                }
            },
        );
    leaf.prop_recursive(3, 16, 3, move |inner| {
        (inner.clone(), option::of(inner.clone()), vec(inner, 0..3)).prop_map(
            |(mut record, next, items)| {
                record.next = next.map(Box::new);
                record.items = items;
                record
            },
        )
    })
}

// --- Encoding with `piecemeal` ---------------------------------------------------------------------------------------

/// Which proto3 fields to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Write every singular field, including those holding their default value.
    Explicit,
    /// Write only the singular fields that `prost` writes: those not holding their default value.
    Canonical,
}

/// The error injected by [`Faults`].
#[derive(Debug)]
struct InjectedFault;

impl fmt::Display for InjectedFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("injected fault")
    }
}

impl Error for InjectedFault {}

fn is_injected(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<InjectedFault>())
}

/// Random fault injection, driven by a seeded PRNG so that failures can be reproduced (and shrunk) by `proptest`.
#[derive(Debug)]
struct Faults {
    state: u64,
    /// One in how many writes fails.
    one_in: u64,
}

impl Faults {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// The state of an encoding pass.
struct Enc {
    mode: Mode,
    faults: Option<Faults>,
}

impl Enc {
    fn new(mode: Mode) -> Self {
        Self { mode, faults: None }
    }

    fn with_faults(seed: u64, one_in: u64) -> Self {
        Self {
            mode: Mode::Explicit,
            faults: Some(Faults {
                state: seed,
                one_in,
            }),
        }
    }

    /// Returns `true` if the singular proto3 field holding `value` should be written.
    fn wants<T: Default + PartialEq>(&self, value: &T) -> bool {
        self.mode == Mode::Explicit || *value != T::default()
    }

    /// Called before every write: returns an error if a fault is injected here.
    fn check(&mut self) -> io::Result<()> {
        let fail = self
            .faults
            .as_mut()
            .is_some_and(|faults| faults.next() % faults.one_in == 0);
        if fail {
            Err(io::Error::other(InjectedFault))
        } else {
            Ok(())
        }
    }

    /// Handles the result of a closure-taking builder method (whose writes are rolled back if the closure fails).
    ///
    /// Returns `Ok(true)` if the closure succeeded, and `Ok(false)` if it failed with an injected fault that the caller
    /// should ignore (as if it had never called the method), and otherwise propagates the error.
    fn region<T>(&mut self, result: io::Result<T>) -> io::Result<bool> {
        match result {
            Ok(_) => Ok(true),
            Err(e) => {
                let swallow =
                    is_injected(&e) && self.faults.as_mut().is_some_and(|f| f.next() % 2 == 0);
                if swallow { Ok(false) } else { Err(e) }
            }
        }
    }
}

/// Writes an enum field, as a generated enum if the value is known, or as a raw `i32` otherwise.
macro_rules! write_enum {
    ($enum:ty, $b:ident . $method:ident ( $value:expr )) => {{
        let value: i32 = $value;
        match <$enum>::try_from(value) {
            Ok(known) => $b.$method(known)?,
            Err(_) => $b.$method(value)?,
        };
    }};
}

fn encode_scalars<S: ScratchBuffer>(
    b: &mut pm::ScalarsBuilder<'_, S>,
    src: &pb::Scalars,
    enc: &mut Enc,
) -> io::Result<()> {
    // `$value` is `src.$field`, or a reference to it.
    macro_rules! fields {
        ($($field:ident => $value:expr),* $(,)?) => {$(
            if enc.wants(&src.$field) {
                enc.check()?;
                b.$field($value)?;
            }
        )*};
    }
    fields!(
        int32_field => src.int32_field,
        int64_field => src.int64_field,
        uint32_field => src.uint32_field,
        uint64_field => src.uint64_field,
        sint32_field => src.sint32_field,
        sint64_field => src.sint64_field,
        bool_field => src.bool_field,
        fixed32_field => src.fixed32_field,
        fixed64_field => src.fixed64_field,
        sfixed32_field => src.sfixed32_field,
        sfixed64_field => src.sfixed64_field,
        float_field => src.float_field,
        double_field => src.double_field,
        string_field => &src.string_field,
        bytes_field => &src.bytes_field,
    );
    if enc.wants(&src.enum_field) {
        enc.check()?;
        write_enum!(pm::Color, b.enum_field(src.enum_field));
    }
    Ok(())
}

/// Writes each listed repeated field of `$src` (in a single call per field), copying it to `$out` if it was written.
macro_rules! write_repeated {
    ($enc:ident, $b:ident, $src:ident, $out:ident, [$($field:ident),* $(,)?]) => {$(
        let result = $b.$field(|rb| {
            for value in &$src.$field {
                $enc.check()?;
                rb.add(value)?;
            }
            Ok(())
        });
        if $enc.region(result)? {
            $out.$field = $src.$field.clone();
        }
    )*};
}

fn encode_repeated<S: ScratchBuffer>(
    b: &mut pm::RepeatedBuilder<'_, S>,
    src: &pb::Repeated,
    enc: &mut Enc,
) -> io::Result<pb::Repeated> {
    let mut out = pb::Repeated::default();
    write_repeated!(
        enc,
        b,
        src,
        out,
        [
            int32_packed,
            int64_packed,
            uint32_packed,
            uint64_packed,
            sint32_packed,
            sint64_packed,
            bool_packed,
            fixed32_packed,
            fixed64_packed,
            sfixed32_packed,
            sfixed64_packed,
            float_packed,
            double_packed,
        ]
    );
    // Write known enum values as generated enums, and unknown ones as raw `i32`s.
    let result = b.enum_packed(|rb| {
        for &value in &src.enum_packed {
            enc.check()?;
            write_enum!(pm::Color, rb.add(value));
        }
        Ok(())
    });
    if enc.region(result)? {
        out.enum_packed = src.enum_packed.clone();
    }
    write_repeated!(
        enc,
        b,
        src,
        out,
        [
            int32_unpacked,
            sint64_unpacked,
            fixed32_unpacked,
            double_unpacked,
            bool_unpacked,
            enum_unpacked,
            string_values,
            bytes_values,
        ]
    );
    Ok(out)
}

fn encode_maps<S: ScratchBuffer>(
    b: &mut pm::MapsBuilder<'_, S>,
    src: &pb::Maps,
    enc: &mut Enc,
) -> io::Result<pb::Maps> {
    let mut out = pb::Maps::default();
    macro_rules! maps {
        ($($field:ident),*) => {$(
            let result = b.$field(|m| {
                for (key, value) in &src.$field {
                    enc.check()?;
                    m.write_entry(key, value)?;
                }
                Ok(())
            });
            if enc.region(result)? {
                out.$field = src.$field.clone();
            }
        )*};
    }
    maps!(
        int32_string,
        int64_sint64,
        uint32_double,
        uint64_float,
        sint32_bytes,
        sint64_enum,
        fixed32_bool,
        fixed64_uint64,
        sfixed32_int32,
        sfixed64_fixed32,
        bool_sfixed64,
        string_uint32
    );
    Ok(out)
}

/// Writes `src` to `b`, returning the message that was actually written: `src`, minus anything discarded because of an
/// injected fault.
fn encode_node<S: ScratchBuffer>(
    b: &mut pm::NodeBuilder<'_, S>,
    src: &pb::Node,
    enc: &mut Enc,
) -> io::Result<pb::Node> {
    let mut out = pb::Node::default();

    if let Some(scalars) = &src.scalars {
        let result = b.scalars(|sb| encode_scalars(sb, scalars, enc));
        if enc.region(result)? {
            out.scalars = Some(scalars.clone());
        }
    }

    if let Some(repeated) = &src.repeated {
        let mut written = None;
        let result = b.repeated(|rb| {
            written = Some(encode_repeated(rb, repeated, enc)?);
            Ok(())
        });
        if enc.region(result)? {
            out.repeated = written;
        }
    }

    if let Some(maps) = &src.maps {
        let mut written = None;
        let result = b.maps(|mb| {
            written = Some(encode_maps(mb, maps, enc)?);
            Ok(())
        });
        if enc.region(result)? {
            out.maps = written;
        }
    }

    if let Some(child) = &src.child {
        let mut written = None;
        let result = b.child(|nb| {
            written = Some(encode_node(nb, child, enc)?);
            Ok(())
        });
        if enc.region(result)? {
            out.child = written.map(Box::new);
        }
    }

    for child in &src.children {
        let mut written = None;
        let result = b.add_children(|nb| {
            written = Some(encode_node(nb, child, enc)?);
            Ok(())
        });
        if enc.region(result)? {
            out.children.extend(written);
        }
    }

    let mut named = BTreeMap::new();
    let result = b.named(|m| {
        for (key, value) in &src.named {
            enc.check()?;
            let mut written = None;
            let result = m.write_entry(key, |nb| {
                written = Some(encode_node(nb, value, enc)?);
                Ok(())
            });
            if enc.region(result)? {
                named.extend(written.map(|node| (key.clone(), node)));
            }
        }
        Ok(())
    });
    if enc.region(result)? {
        out.named = named;
    }

    if let Some(choice) = &src.choice {
        let mut written = None;
        let result = b.choice(|c| {
            enc.check()?;
            written = Some(match choice {
                Choice::Number(v) => c.number(*v).map(|()| choice.clone())?,
                Choice::Text(v) => c.text(v).map(|()| choice.clone())?,
                Choice::Color(v) => {
                    write_enum!(pm::Color, c.color(*v));
                    choice.clone()
                }
                Choice::Data(v) => c.data(v).map(|()| choice.clone())?,
                Choice::Ratio(v) => c.ratio(*v).map(|()| choice.clone())?,
                Choice::Node(node) => {
                    let mut node_written = None;
                    c.node(|nb| {
                        node_written = Some(encode_node(nb, node, enc)?);
                        Ok(())
                    })?;
                    Choice::Node(Box::new(node_written.expect("closure succeeded")))
                }
            });
            Ok(())
        });
        if enc.region(result)? {
            out.choice = written;
        }
    }

    if enc.wants(&src.trailer) {
        enc.check()?;
        b.trailer(src.trailer)?;
        out.trailer = src.trailer;
    }

    Ok(out)
}

/// Builds `src` as a top-level message with `scratch`, returning the encoding and the message actually written.
///
/// If an injected fault propagates out of the top-level builder, the builder is dropped without being finished.
fn encode_with<S: ScratchBuffer>(
    scratch: &mut ScratchWriter<S>,
    src: &pb::Node,
    enc: &mut Enc,
    length_delimited: bool,
) -> io::Result<(Vec<u8>, pb::Node)> {
    let mut b = pm::NodeBuilder::new(scratch);
    let written = encode_node(&mut b, src, enc)?;
    let mut out = Vec::new();
    if length_delimited {
        b.finish_length_delimited(&mut out)?;
    } else {
        b.finish(&mut out)?;
    }
    Ok((out, written))
}

fn encode(src: &pb::Node, mode: Mode) -> Vec<u8> {
    let mut scratch = ScratchWriter::default();
    encode_with(&mut scratch, src, &mut Enc::new(mode), false)
        .expect("encoding without faults succeeds")
        .0
}

fn encode_record<S: ScratchBuffer>(
    b: &mut pm2::RecordBuilder<'_, S>,
    src: &pb2::Record,
) -> io::Result<()> {
    // Proto2 fields have presence, so every set field is written, whatever its value.
    b.id(src.id)?;
    if let Some(delta) = src.delta {
        b.delta(delta)?;
    }
    if let Some(label) = &src.label {
        b.label(label)?;
    }
    if let Some(kind) = src.kind {
        write_enum!(pm2::Kind, b.kind(kind));
    }
    if let Some(weight) = src.weight {
        b.weight(weight)?;
    }
    if let Some(payload) = &src.payload {
        b.payload(payload)?;
    }
    b.packed_values(|rb| rb.add_many(&src.packed_values))?
        .unpacked_values(|rb| rb.add_many(&src.unpacked_values))?
        .kinds(|rb| {
            rb.add_many_mapped(&src.kinds, |&v| {
                pm2::Kind::try_from(v).expect("closed enum values are known")
            })
        })?;
    if let Some(next) = &src.next {
        b.next(|rb| encode_record(rb, next))?;
    }
    for item in &src.items {
        b.add_items(|rb| encode_record(rb, item))?;
    }
    Ok(())
}

// --- Comparison ------------------------------------------------------------------------------------------------------

/// Returns `true` if `a` and `b` are the same message.
///
/// NaNs aren't equal to themselves, so messages containing them are compared by their (`prost`) encoding instead, which
/// is deterministic (map entries are ordered by key), and preserves the bits of every float.
fn same<M: Message + PartialEq>(a: &M, b: &M) -> bool {
    a == b || a.encode_to_vec() == b.encode_to_vec()
}

/// Removes map entries with a default key or value, recursively.
///
/// `prost` doesn't write a default key or value within a map entry, while `piecemeal` always writes both, so the
/// encodings of such entries differ (while decoding to the same entry).
fn without_default_map_entries(node: &mut pb::Node) {
    fn retain<K: Ord + Default, V: Default + PartialEq>(map: &mut BTreeMap<K, V>) {
        map.retain(|k, v| *k != K::default() && *v != V::default());
    }

    if let Some(maps) = &mut node.maps {
        retain(&mut maps.int32_string);
        retain(&mut maps.int64_sint64);
        retain(&mut maps.uint32_double);
        retain(&mut maps.uint64_float);
        retain(&mut maps.sint32_bytes);
        retain(&mut maps.sint64_enum);
        retain(&mut maps.fixed32_bool);
        retain(&mut maps.fixed64_uint64);
        retain(&mut maps.sfixed32_int32);
        retain(&mut maps.sfixed64_fixed32);
        retain(&mut maps.bool_sfixed64);
        retain(&mut maps.string_uint32);
    }
    let nested = node
        .child
        .as_deref_mut()
        .into_iter()
        .chain(&mut node.children)
        .chain(node.named.values_mut());
    for nested in nested {
        without_default_map_entries(nested);
    }
    if let Some(Choice::Node(nested)) = &mut node.choice {
        without_default_map_entries(nested);
    }
    retain(&mut node.named);
}

// --- Tests -----------------------------------------------------------------------------------------------------------

proptest! {
    /// Writing every field explicitly (including proto3 defaults) decodes to the original message.
    #[test]
    fn explicit_encoding_decodes_to_original(src in node()) {
        let bytes = encode(&src, Mode::Explicit);
        let decoded = pb::Node::decode(bytes.as_slice()).expect("prost decodes piecemeal's output");
        prop_assert!(same(&decoded, &src), "decoded {decoded:?}\noriginal {src:?}");
    }

    /// Writing the fields that `prost` writes produces exactly `prost`'s encoding.
    #[test]
    fn canonical_encoding_matches_prost(mut src in node()) {
        without_default_map_entries(&mut src);
        let bytes = encode(&src, Mode::Canonical);
        prop_assert_eq!(&bytes, &src.encode_to_vec(), "message: {:?}", src);
        let decoded = pb::Node::decode(bytes.as_slice()).expect("prost decodes piecemeal's output");
        prop_assert!(same(&decoded, &src));
    }

    /// Proto2 messages, where every set field is written, match `prost`'s encoding exactly.
    #[test]
    fn proto2_encoding_matches_prost(src in record()) {
        let mut scratch = ScratchWriter::default();
        let mut b = pm2::RecordBuilder::new(&mut scratch);
        encode_record(&mut b, &src).unwrap();
        let mut bytes = Vec::new();
        b.finish(&mut bytes).unwrap();
        prop_assert_eq!(&bytes, &src.encode_to_vec(), "message: {:?}", src);
        let decoded = pb2::Record::decode(bytes.as_slice()).expect("prost decodes piecemeal's output");
        prop_assert!(same(&decoded, &src));
    }

    /// A scratch writer reused across many messages, some of which fail part-way through (with the failure either
    /// ignored by an enclosing closure, discarding just the part that failed, or aborting the whole message), always
    /// produces the right output for the messages that are finished.
    #[test]
    fn reused_scratch_writer_survives_faults(
        messages in vec((node(), any::<u64>(), prop::sample::select(vec![0u64, 3, 10, 40, 200]), any::<bool>()), 1..6),
        reset_after_abort in any::<bool>(),
    ) {
        let mut scratch = ScratchWriter::with_capacity(64);
        for (src, seed, one_in, length_delimited) in &messages {
            let mut enc = if *one_in == 0 { Enc::new(Mode::Explicit) } else { Enc::with_faults(*seed, *one_in) };
            match encode_with(&mut scratch, src, &mut enc, *length_delimited) {
                Ok((bytes, written)) => {
                    prop_assert!(scratch.is_empty(), "finishing resets the scratch writer");
                    if *one_in == 0 {
                        prop_assert!(same(&written, src));
                    }

                    let decoded = if *length_delimited {
                        pb::Node::decode_length_delimited(bytes.as_slice())
                    } else {
                        pb::Node::decode(bytes.as_slice())
                    };
                    let decoded = decoded.expect("prost decodes piecemeal's output");
                    prop_assert!(same(&decoded, &written), "decoded {decoded:?}\nwritten {written:?}");

                    // The output is identical to that of a fresh scratch writer given just what was written.
                    let (fresh, _) = encode_with(&mut ScratchWriter::default(), &written, &mut Enc::new(Mode::Explicit), *length_delimited)
                        .expect("encoding without faults succeeds");
                    prop_assert_eq!(bytes, fresh);
                }
                Err(e) => {
                    prop_assert!(is_injected(&e), "unexpected error: {e}");
                    // The next builder's constructor resets the writer, but it can also be reset explicitly.
                    if reset_after_abort {
                        scratch.reset();
                        prop_assert!(scratch.is_empty());
                    }
                }
            }
        }
    }
}
