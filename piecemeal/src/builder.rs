//! Builders for repeated and map fields.
//!
//! Generated builders write singular fields directly, but repeated scalar fields and map fields take a closure, which is
//! given one of the builders in this module to add elements or entries with. (Repeated *message* fields don't need one:
//! their generated `add_<field>` method is called once per message.)
//!
//! | Field                                  | Closure argument                                      |
//! |----------------------------------------|-------------------------------------------------------|
//! | `repeated int64 values`                | [`RepeatedBuilder<'_, S, Varint<i64>>`][RepeatedBuilder] |
//! | `repeated string names`                | [`RepeatedBuilder<'_, S, Str>`][RepeatedBuilder]      |
//! | `map<string, int32> counts`            | [`GenericMapBuilder<'_, S, Str, Varint<i32>>`][GenericMapBuilder] |
//! | `map<string, Author> authors`          | [`MessageMapBuilder<'_, S, Str, Author>`][MessageMapBuilder] |
//!
//! Here, `S` is the [`ScratchBuffer`] type of the [`ScratchWriter`], and the other type parameters are [marker
//! types](crate::types::protobuf) naming the Protocol Buffers types of the elements, keys, and values (or, for message
//! values, the generated type named after the message).
//!
//! In every case, if the closure returns an error, everything it wrote is rolled back, and the error is returned by
//! the field method, so the message being built stays valid. Closures should therefore propagate errors with `?`,
//! rather than ignoring them.

use std::{fmt, io, marker::PhantomData};

use crate::{
    __private::MessageBuilder,
    ScratchBuffer, ScratchWriter,
    encoding::Encoder,
    helpers::tag,
    types::{MapKey, ProtobufType, ProtobufValue, WireType},
};

/// A builder for the entries of a map field with scalar (or enum) values.
///
/// Passed to the closure given to the generated builder method for a map field with scalar values. Each call to
/// [`write_entry`](Self::write_entry) writes one map entry. If the closure returns an error, every entry it wrote is
/// rolled back.
///
/// `K` and `V` are the [marker types](crate::types::protobuf) of the key and value: for example, a `map<string,
/// int64>` field gets a `GenericMapBuilder<'_, S, Str, Varint<i64>>`. Keys and values accept the same Rust types as
/// singular fields of the same type, including references.
///
/// Entries are written in the order they are added, and duplicate keys are written as-is: decoders keep the last entry
/// for each key.
///
/// # Example
///
/// Given the field `map<string, string> metadata = 6;` in the message `Post`:
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> std::io::Result<()> {
/// use std::collections::BTreeMap;
///
/// use piecemeal::ScratchWriter;
/// use protos::blog::PostBuilder;
///
/// let labels = BTreeMap::from([("lang".to_string(), "en".to_string())]);
///
/// let mut scratch = ScratchWriter::new(Vec::new());
/// let mut post = PostBuilder::new(&mut scratch);
/// post.metadata(|metadata| {
///     metadata.write_entry("author", "Jane")?;
///     // Borrowed keys and values work too.
///     for (key, value) in &labels {
///         metadata.write_entry(key, value)?;
///     }
///     Ok(())
/// })?;
///
/// let mut output = Vec::new();
/// post.finish(&mut output)?;
/// assert_eq!(output, b"\x32\x0e\x0a\x06author\x12\x04Jane\x32\x0a\x0a\x04lang\x12\x02en");
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
#[must_use]
pub struct GenericMapBuilder<'w, S, K, V> {
    field_tag: u32,
    writer: &'w mut ScratchWriter<S>,
    _key_type: PhantomData<K>,
    _value_type: PhantomData<V>,
}

impl<S, K, V> fmt::Debug for GenericMapBuilder<'_, S, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GenericMapBuilder")
            .field("field_number", &(self.field_tag >> 3))
            .finish_non_exhaustive()
    }
}

impl<'w, S, K, V> GenericMapBuilder<'w, S, K, V>
where
    S: ScratchBuffer,
    K: MapKey,
    V: ProtobufType,
{
    /// Creates a new `GenericMapBuilder` with the given field number and scratch writer.
    pub(crate) fn new(field_number: u32, writer: &'w mut ScratchWriter<S>) -> Self {
        Self {
            field_tag: tag(field_number, WireType::LengthDelimited),
            writer,
            _key_type: PhantomData,
            _value_type: PhantomData,
        }
    }

    /// Writes an entry to the map.
    ///
    /// # Errors
    ///
    /// Returns an error if writing to the scratch buffer fails (which `Vec<u8>` never does, but a custom
    /// [`ScratchBuffer`] may), in which case the entry is rolled back.
    pub fn write_entry<K2, V2>(&mut self, key: K2, value: V2) -> io::Result<()>
    where
        K: ProtobufValue<K2>,
        V: ProtobufValue<V2>,
    {
        self.writer.write_message_field(self.field_tag, |sw| {
            K::write_field(sw, 1, &key)?;
            V::write_field(sw, 2, &value)
        })
    }
}

/// A builder for the entries of a map field with message values.
///
/// Similar to [`GenericMapBuilder`], but for message value types. Passed to the closure given to the generated builder
/// method for a map field with message values. Each call to [`write_entry`](Self::write_entry) writes one map entry,
/// whose value is populated by a closure given the value message's builder. If the closure given to the field method
/// returns an error, every entry it wrote is rolled back.
///
/// `K` is the [marker type](crate::types::protobuf) of the key, and `V` is the generated type named after the value's
/// message: for example, a `map<string, Author>` field gets a `MessageMapBuilder<'_, S, Str, Author>`, whose entries'
/// values are written by an `AuthorBuilder`.
///
/// # Example
///
/// Given the field `map<string, Author> contributors = 15;` in the message `Post`:
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> std::io::Result<()> {
/// use piecemeal::ScratchWriter;
/// use protos::blog::PostBuilder;
///
/// let mut scratch = ScratchWriter::new(Vec::new());
/// let mut post = PostBuilder::new(&mut scratch);
/// post.contributors(|contributors| {
///     contributors.write_entry("editor", |author| {
///         author.name("Jane")?;
///         Ok(())
///     })
/// })?;
///
/// let mut output = Vec::new();
/// post.finish(&mut output)?;
/// assert_eq!(output, b"\x7a\x10\x0a\x06editor\x12\x06\x0a\x04Jane");
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
#[must_use]
pub struct MessageMapBuilder<'w, S, K, V> {
    field_tag: u32,
    writer: &'w mut ScratchWriter<S>,
    _key_type: PhantomData<K>,
    _value_type: PhantomData<V>,
}

impl<S, K, V> fmt::Debug for MessageMapBuilder<'_, S, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageMapBuilder")
            .field("field_number", &(self.field_tag >> 3))
            .finish_non_exhaustive()
    }
}

impl<'w, S, K, V> MessageMapBuilder<'w, S, K, V>
where
    S: ScratchBuffer,
    K: MapKey,
    V: MessageBuilder<S>,
{
    /// Creates a new `MessageMapBuilder` with the given field number and scratch writer.
    pub(crate) fn new(field_number: u32, writer: &'w mut ScratchWriter<S>) -> Self {
        Self {
            field_tag: tag(field_number, WireType::LengthDelimited),
            writer,
            _key_type: PhantomData,
            _value_type: PhantomData,
        }
    }

    /// Writes an entry to the map, with the key `key`, and a value message populated by `f`.
    ///
    /// `f` receives the builder for the value message. If it sets no fields, the entry's value is an empty message.
    ///
    /// # Errors
    ///
    /// Returns an error if `f` returns an error, or if writing to the scratch buffer fails (which `Vec<u8>` never does,
    /// but a custom [`ScratchBuffer`] may). Either way, the entry is rolled back entirely, so the enclosing message
    /// remains valid.
    // The value builder borrows this map builder for `'s`, rather than for any lifetime (`for<'a>`): since builders are
    // named through a generic associated type with an `S: 'a` bound, a higher-ranked bound would require `S: 'static`,
    // which would rule out calling this from code that is generic over the scratch buffer type.
    pub fn write_entry<'s, K2, F>(&'s mut self, key: K2, f: F) -> io::Result<()>
    where
        K: ProtobufValue<K2>,
        F: FnOnce(&mut V::Builder<'s>) -> io::Result<()>,
    {
        let field_tag = self.field_tag;
        let writer: &'s mut ScratchWriter<S> = self.writer;
        let snapshot = writer.snapshot();

        // Map entries are just like a series of repeated messages, where the message has two fields: the key (field 1),
        // and the value (field 2).
        let opened = (|| {
            writer.write_tag(field_tag)?;
            let entry = writer.open_message();
            K::write_field(writer, 1, &key)?;
            writer.write_tag(tag(2, WireType::LengthDelimited))?;
            let value = writer.open_message();
            Ok((entry, value))
        })();
        let (entry, value) = match opened {
            Ok(opened) => opened,
            Err(e) => {
                writer.rollback(snapshot);
                return Err(e);
            }
        };

        // The value builder takes the writer for the rest of `'s`, and gives it back once the callback is done.
        let mut builder = V::from_writer(writer);
        let result = f(&mut builder);
        let writer = V::into_writer(builder);

        let result = result
            .and_then(|()| writer.close_message(value))
            .and_then(|()| writer.close_message(entry));
        if result.is_err() {
            writer.rollback(snapshot);
        }
        result
    }
}

/// A builder for the elements of a repeated scalar (or enum) field.
///
/// Passed to the closure given to the generated builder method for a repeated scalar field. Elements are added with
/// [`add`](Self::add), [`add_many`](Self::add_many), and [`add_many_mapped`](Self::add_many_mapped), and are written in
/// the order they are added.
///
/// `T` is the [marker type](crate::types::protobuf) of the elements: for example, a `repeated int64` field gets a
/// `RepeatedBuilder<'_, S, Varint<i64>>`, which accepts any Rust value an `int64` field accepts (`i64`, narrower
/// integers, and references to them).
///
/// # Example
///
/// Given the fields `repeated string tags = 4;` and `repeated int64 edit_timestamps = 16;` in the (`proto3`) message
/// `Post`:
///
/// ```
/// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
/// # #[cfg(feature = "__docs")]
/// # fn main() -> std::io::Result<()> {
/// use piecemeal::ScratchWriter;
/// use protos::blog::PostBuilder;
///
/// let tags = vec!["rust".to_string(), "protobuf".to_string()];
///
/// let mut scratch = ScratchWriter::new(Vec::new());
/// let mut post = PostBuilder::new(&mut scratch);
/// post.tags(|t| t.add_many(&tags))?
///     .edit_timestamps(|ts| {
///         ts.add(1)?;
///         ts.add_many([300, 301])
///     })?;
///
/// let mut output = Vec::new();
/// post.finish(&mut output)?;
/// assert_eq!(
///     output,
///     // `tags` is a repeated string: one tagged record per element.
///     // `edit_timestamps` is packed: a single record holding every element.
///     b"\x22\x04rust\x22\x08protobuf\x82\x01\x05\x01\xac\x02\xad\x02",
/// );
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "__docs"))] fn main() {}
/// ```
///
/// # Packed fields
///
/// For packed repeated fields (the default for scalar numeric fields in proto3, or `[packed = true]` in proto2), every
/// value added through this builder -- whether by [`add`](Self::add), [`add_many`](Self::add_many), or
/// [`add_many_mapped`](Self::add_many_mapped), in any combination -- is appended to a single packed record, which is
/// the canonical encoding. If no values are added, the field is omitted entirely.
///
/// For unpacked fields, each value is written as its own tagged field.
#[must_use]
pub struct RepeatedBuilder<'w, S, T> {
    field_tag: u32,
    packed: bool,
    writer: &'w mut ScratchWriter<S>,
    _value_type: PhantomData<T>,
}

impl<S, T> fmt::Debug for RepeatedBuilder<'_, S, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepeatedBuilder")
            .field("field_number", &(self.field_tag >> 3))
            .field("packed", &self.packed)
            .finish_non_exhaustive()
    }
}

impl<'w, S, T> RepeatedBuilder<'w, S, T>
where
    S: ScratchBuffer,
    T: ProtobufType,
{
    /// Creates a new `RepeatedBuilder` with the given field number and scratch writer.
    ///
    /// If `packed` is `true`, the caller must have already opened the packed record (tag and length) for the field, as
    /// values are written without tags.
    pub(crate) fn new(field_number: u32, packed: bool, writer: &'w mut ScratchWriter<S>) -> Self {
        Self {
            field_tag: tag(field_number, T::wire_type()),
            packed,
            writer,
            _value_type: PhantomData,
        }
    }

    /// Adds a value to the repeated field.
    ///
    /// # Errors
    ///
    /// Returns an error if writing to the scratch buffer fails (which `Vec<u8>` never does, but a custom
    /// [`ScratchBuffer`] may). Return it from the closure (with `?`), so that the field method rolls back the elements
    /// it added.
    pub fn add<V>(&mut self, value: V) -> io::Result<()>
    where
        T: ProtobufValue<V>,
    {
        if !self.packed {
            self.writer.write_tag(self.field_tag)?;
        }

        T::write_value(self.writer, &value)
    }

    /// Adds every value from an iterator to the repeated field.
    ///
    /// If the iterator is empty, nothing is written. Collections can be passed by value or by reference (`vec`,
    /// `&vec`, or `vec.iter()`), as the elements' marker type accepts references.
    ///
    /// # Errors
    ///
    /// Same as [`add`](Self::add). If an error occurs, the values before it have already been added.
    pub fn add_many<I, IT>(&mut self, values: I) -> io::Result<()>
    where
        I: IntoIterator<Item = IT>,
        T: ProtobufValue<IT>,
    {
        self.add_many_mapped(values, std::convert::identity)
    }

    /// Adds every value from an iterator to the repeated field, after converting each with `map`.
    ///
    /// `map` is called once per value, in iteration order, and may be stateful. If the iterator is empty, nothing is
    /// written. This is useful for writing a field of your own data structures without collecting the values first.
    ///
    /// # Example
    ///
    /// ```
    /// # #[cfg(feature = "__docs")] mod protos { pub use piecemeal::docs::blog; }
    /// # #[cfg(feature = "__docs")]
    /// # fn main() -> std::io::Result<()> {
    /// use piecemeal::ScratchWriter;
    /// use protos::blog::PostBuilder;
    ///
    /// struct Edit {
    ///     timestamp: i64,
    /// }
    ///
    /// let edits = [Edit { timestamp: 1 }, Edit { timestamp: 2 }];
    ///
    /// let mut scratch = ScratchWriter::new(Vec::new());
    /// let mut post = PostBuilder::new(&mut scratch);
    /// post.edit_timestamps(|ts| ts.add_many_mapped(&edits, |edit| edit.timestamp))?;
    ///
    /// let mut output = Vec::new();
    /// post.finish(&mut output)?;
    /// assert_eq!(output, b"\x82\x01\x02\x01\x02");
    /// # Ok(())
    /// # }
    /// # #[cfg(not(feature = "__docs"))] fn main() {}
    /// ```
    ///
    /// # Errors
    ///
    /// Same as [`add`](Self::add). If an error occurs, the values before it have already been added.
    pub fn add_many_mapped<I, IT, F, R>(&mut self, values: I, mut map: F) -> io::Result<()>
    where
        I: IntoIterator<Item = IT>,
        F: FnMut(IT) -> R,
        T: ProtobufValue<R>,
    {
        for value in values {
            self.add(map(value))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        __private::{finish, write_map, write_message_map, write_repeated},
        ScratchWriter,
        types::protobuf::{Bytes, Str, Varint},
    };

    fn finish_to_vec(w: &mut ScratchWriter<Vec<u8>>) -> Vec<u8> {
        let mut out = Vec::new();
        finish(w, &mut out).unwrap();
        out
    }

    #[test]
    fn repeated_string_accepts_borrowed_collections() {
        let names = vec![String::from("a"), String::from("bc")];
        let expected = [0x0a, 0x01, b'a', 0x0a, 0x02, b'b', b'c'];

        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Str, _>(&mut w, 1, true, |r| r.add_many(&names)).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);

        write_repeated::<_, Str, _>(&mut w, 1, true, |r| r.add_many(names.iter())).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);

        write_repeated::<_, Str, _>(&mut w, 1, true, |r| {
            r.add(&names[0])?;
            r.add(names[1].as_str())
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);

        let borrowed: Vec<&str> = names.iter().map(String::as_str).collect();
        write_repeated::<_, Str, _>(&mut w, 1, true, |r| r.add_many(&borrowed)).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);
    }

    #[test]
    fn repeated_bytes_accepts_borrowed_collections() {
        let blobs: Vec<Vec<u8>> = vec![vec![1], vec![2, 3]];
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Bytes, _>(&mut w, 1, true, |r| {
            r.add_many(&blobs)?;
            r.add([4u8; 2])?;
            r.add(&[5u8][..])
        })
        .unwrap();
        assert_eq!(
            finish_to_vec(&mut w),
            [
                0x0a, 0x01, 1, 0x0a, 0x02, 2, 3, 0x0a, 0x02, 4, 4, 0x0a, 0x01, 5
            ]
        );
    }

    #[test]
    fn repeated_int64_accepts_borrowed_narrower_integers() {
        let values: Vec<u32> = vec![1, 300];
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<i64>, _>(&mut w, 1, true, |r| r.add_many(&values)).unwrap();
        // Packed: tag (field 1, length-delimited), length 3, then 0x01 and 0xAC 0x02.
        assert_eq!(finish_to_vec(&mut w), [0x0a, 0x03, 0x01, 0xAC, 0x02]);

        write_repeated::<_, Varint<i64>, _>(&mut w, 1, false, |r| r.add_many(values.iter()))
            .unwrap();
        assert_eq!(finish_to_vec(&mut w), [0x08, 0x01, 0x08, 0xAC, 0x02]);
    }

    #[test]
    fn map_accepts_borrowed_string_keys_and_values() {
        let key = String::from("k");
        let value = String::from("v");
        let expected = [0x0a, 0x06, 0x0a, 0x01, b'k', 0x12, 0x01, b'v'];

        let mut w = ScratchWriter::new(Vec::new());
        write_map::<_, Str, Str, _>(&mut w, 1, |m| m.write_entry(&key, &value)).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);

        write_map::<_, Str, Str, _>(&mut w, 1, |m| m.write_entry(key.clone(), "v")).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);

        let borrowed: &str = "k";
        write_map::<_, Str, Varint<u64>, _>(&mut w, 1, |m| m.write_entry(&borrowed, 7u32)).unwrap();
        assert_eq!(
            finish_to_vec(&mut w),
            [0x0a, 0x05, 0x0a, 0x01, b'k', 0x10, 0x07]
        );
    }

    #[test]
    fn add_many_mapped_accepts_stateful_closures() {
        // `map` is `FnMut`, so it can carry state between values (here, delta-encoding).
        let values = [10u32, 12, 15];
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, true, |r| {
            let mut prev = 0;
            r.add_many_mapped(values, |v| {
                let delta = v - prev;
                prev = v;
                delta
            })
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), [0x0a, 0x03, 10, 2, 3]);

        // Also unpacked, and with non-`'static` borrowed items.
        let borrowed = [&values[0], &values[1]];
        let mut calls = 0;
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, false, |r| {
            r.add_many_mapped(borrowed.iter(), |v| {
                calls += 1;
                **v
            })
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(finish_to_vec(&mut w), [0x08, 10, 0x08, 12]);
    }

    #[test]
    fn packed_add_and_add_many_share_one_record() {
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, true, |r| {
            r.add(1u32)?;
            r.add_many([2u32, 3])?;
            r.add_many(std::iter::empty::<u32>())?;
            r.add(300u32)?;
            r.add_many_mapped([4u32], |v| v + 1)
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), [0x0a, 0x06, 1, 2, 3, 0xAC, 0x02, 5]);
    }

    #[test]
    fn packed_empty_writes_nothing() {
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, true, |_| Ok(())).unwrap();
        write_repeated::<_, Varint<u32>, _>(&mut w, 2, true, |r| r.add_many(Vec::<u32>::new()))
            .unwrap();
        write_repeated::<_, Varint<u32>, _>(&mut w, 3, false, |r| r.add_many(Vec::<u32>::new()))
            .unwrap();
        assert_eq!(finish_to_vec(&mut w), []);
    }

    #[test]
    fn unpacked_add_and_add_many_write_tagged_values() {
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, false, |r| {
            r.add(1u32)?;
            r.add_many([2u32, 3])
        })
        .unwrap();
        assert_eq!(finish_to_vec(&mut w), [0x08, 1, 0x08, 2, 0x08, 3]);
    }

    #[test]
    fn packed_rolls_back_on_error() {
        let mut w = ScratchWriter::new(Vec::new());
        write_repeated::<_, Varint<u32>, _>(&mut w, 1, true, |r| {
            r.add(1u32)?;
            Err(std::io::Error::other("boom"))
        })
        .unwrap_err();
        assert_eq!(finish_to_vec(&mut w), []);
    }

    #[test]
    fn map_rolls_back_all_entries_on_error() {
        let mut w = ScratchWriter::new(Vec::new());
        write_map::<_, Str, Varint<u32>, _>(&mut w, 1, |m| m.write_entry("a", 1u32)).unwrap();
        let err = write_map::<_, Str, Varint<u32>, _>(&mut w, 1, |m| {
            m.write_entry("b", 2u32)?;
            m.write_entry("c", 3u32)?;
            Err(std::io::Error::other("boom"))
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "boom");
        assert_eq!(
            finish_to_vec(&mut w),
            [0x0a, 0x05, 0x0a, 0x01, b'a', 0x10, 0x01]
        );
    }

    #[test]
    fn message_map_rolls_back_all_entries_on_error() {
        use crate::__private::{MessageBuilder, MessageBuilderBase, write_field};

        // A hand-written message type with a single `uint32` field 1.
        struct Msg;
        struct MsgBuilder<'w>(&'w mut ScratchWriter<Vec<u8>>);
        impl MessageBuilderBase<Vec<u8>> for Msg {
            type Builder<'a> = MsgBuilder<'a>;
        }
        impl MessageBuilder<Vec<u8>> for Msg {
            fn from_writer<'w>(writer: &'w mut ScratchWriter<Vec<u8>>) -> MsgBuilder<'w> {
                MsgBuilder(writer)
            }
            fn into_writer<'w>(builder: Self::Builder<'w>) -> &'w mut ScratchWriter<Vec<u8>> {
                builder.0
            }
        }

        let mut w = ScratchWriter::new(Vec::new());
        write_message_map::<_, Str, Msg, _>(&mut w, 1, |m| {
            m.write_entry("a", |b| write_field::<Varint<u32>, _, _>(b.0, 1, &7u32))
        })
        .unwrap();
        write_message_map::<_, Str, Msg, _>(&mut w, 1, |m| {
            m.write_entry("b", |b| write_field::<Varint<u32>, _, _>(b.0, 1, &8u32))?;
            m.write_entry("c", |_| Err(std::io::Error::other("boom")))
        })
        .unwrap_err();
        assert_eq!(
            finish_to_vec(&mut w),
            [0x0a, 0x07, 0x0a, 0x01, b'a', 0x12, 0x02, 0x08, 0x07]
        );
    }

    /// A hand-written message type with a single `uint32` field 1, usable with any scratch buffer type.
    struct GenericMsg;
    struct GenericMsgBuilder<'w, S>(&'w mut ScratchWriter<S>);
    impl<S: crate::ScratchBuffer> crate::__private::MessageBuilderBase<S> for GenericMsg {
        type Builder<'a>
            = GenericMsgBuilder<'a, S>
        where
            S: 'a;
    }
    impl<S: crate::ScratchBuffer> crate::__private::MessageBuilder<S> for GenericMsg {
        fn from_writer<'w>(writer: &'w mut ScratchWriter<S>) -> Self::Builder<'w> {
            GenericMsgBuilder(writer)
        }
        fn into_writer<'w>(builder: Self::Builder<'w>) -> &'w mut ScratchWriter<S> {
            builder.0
        }
    }

    fn write_value<S: crate::ScratchBuffer>(
        b: &mut GenericMsgBuilder<'_, S>,
        value: u32,
    ) -> std::io::Result<()> {
        crate::__private::write_field::<Varint<u32>, _, _>(b.0, 1, &value)
    }

    /// Writes entries to a message map from code that is generic over the scratch buffer type: this must not require
    /// `S: 'static`.
    fn write_entries<S: crate::ScratchBuffer>(w: &mut ScratchWriter<S>) -> std::io::Result<()> {
        write_message_map::<_, Str, GenericMsg, _>(w, 1, |m| {
            m.write_entry("a", |b| write_value(b, 7))?;
            m.write_entry("b", |b| write_value(b, 8))
        })
    }

    #[test]
    fn message_map_entries_from_code_generic_over_scratch_buffer() {
        let expected = [
            0x0a, 0x07, 0x0a, 0x01, b'a', 0x12, 0x02, 0x08, 0x07, 0x0a, 0x07, 0x0a, 0x01, b'b',
            0x12, 0x02, 0x08, 0x08,
        ];

        // A borrowed (non-`'static`) scratch buffer.
        let mut buf = Vec::new();
        let mut w = ScratchWriter::new(&mut buf);
        write_entries(&mut w).unwrap();
        let mut out = Vec::new();
        finish(&mut w, &mut out).unwrap();
        assert_eq!(out, expected);

        let mut w = ScratchWriter::new(Vec::new());
        write_entries(&mut w).unwrap();
        assert_eq!(finish_to_vec(&mut w), expected);
    }

    #[test]
    fn message_map_entry_rolls_back_when_key_or_value_fails() {
        let mut w = ScratchWriter::new(Vec::new());
        write_message_map::<_, Str, GenericMsg, _>(&mut w, 1, |m| {
            m.write_entry("a", |b| write_value(b, 7))?;
            // A failed entry is rolled back on its own, and the map can carry on.
            m.write_entry("b", |b| {
                write_value(b, 8)?;
                Err(std::io::Error::other("boom"))
            })
            .unwrap_err();
            m.write_entry("c", |_| Ok(()))
        })
        .unwrap();
        assert_eq!(
            finish_to_vec(&mut w),
            [
                0x0a, 0x07, 0x0a, 0x01, b'a', 0x12, 0x02, 0x08, 0x07, 0x0a, 0x05, 0x0a, 0x01, b'c',
                0x12, 0x00
            ]
        );
    }
}
