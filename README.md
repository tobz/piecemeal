# piecemeal

[![crates.io](https://img.shields.io/crates/v/piecemeal.svg)](https://crates.io/crates/piecemeal)
[![docs.rs](https://img.shields.io/docsrs/piecemeal)](https://docs.rs/piecemeal)
[![CI](https://github.com/tobz/piecemeal/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/tobz/piecemeal/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/crates/l/piecemeal.svg)](#license)
[![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-blue.svg)](#minimum-supported-rust-version)

`piecemeal` encodes Protocol Buffers messages **incrementally**, one field at a time, straight from your own data. It
doesn't fill in message structs first. `piecemeal-build` reads `.proto` files from your `build.rs` and generates a
*builder* for each message, with one method per field. Each method encodes its field immediately. Nested messages,
repeated fields, maps, and oneofs are written by closures, so their contents can come from iterators, borrowed data, or
any loop, with no intermediate `String`s, `Vec`s, or `Box`ed sub-messages. The output is the standard wire format,
readable by any Protocol Buffers decoder. `piecemeal` is **encode-only**: it cannot deserialize messages.

## Installation

Add both crates, with **the same version** (see [Version compatibility](#version-compatibility)):

```toml
[dependencies]
piecemeal = "0.1"

[build-dependencies]
piecemeal-build = "0.1"
```

`piecemeal-build` has its own `.proto` parser, so `protoc` doesn't need to be installed.

## Quick start

Write a `.proto` file, such as `protos/tutorial.proto`:

```proto
syntax = "proto3";
package tutorial;

message Person {
    string name = 1;
    int32 age = 2;
    string email = 3;
}

message Greeting {
    string message = 1;
    Person sender = 2;
}
```

Generate code for it from `build.rs`. The code is written to Cargo's `OUT_DIR`, and Cargo reruns the build script
whenever one of the `.proto` files changes:

```rust
// build.rs
fn main() -> Result<(), piecemeal_build::Error> {
    piecemeal_build::ConfigBuilder::new()
        .input_files(&["protos/tutorial.proto"])
        .include_paths(&["protos"])
        .compile()
}
```

Include the generated code in your crate. The generated `mod.rs` declares one module for each `.proto` package (here,
`tutorial`):

```rust
// src/lib.rs (or src/main.rs)
pub mod protos {
    include!(concat!(env!("OUT_DIR"), "/mod.rs"));
}
```

Each message `Person` gets a builder, `PersonBuilder`. You create a top-level builder from a `ScratchWriter`, and
`finish` writes the encoded message to any `std::io::Write`:

```rust
use piecemeal::ScratchWriter;
use protos::tutorial::{GreetingBuilder, PersonBuilder};

// Create one scratch writer, and reuse it for every message.
let mut scratch = ScratchWriter::new(Vec::new());

// Scalar fields take their values directly. Strings and bytes can be borrowed.
let mut person = PersonBuilder::new(&mut scratch);
person.name("Alice")?.age(30)?;

let mut output = Vec::new();
person.finish(&mut output)?;
assert_eq!(output, b"\x0a\x05Alice\x10\x1e");

// Embedded messages are written by a closure, which is given the embedded message's builder.
let mut greeting = GreetingBuilder::new(&mut scratch);
greeting
    .message("Hi")?
    .sender(|sender| {
        sender.name("Alice")?.age(30)?;
        Ok(())
    })?;

output.clear();
greeting.finish(&mut output)?;
assert_eq!(output, b"\x0a\x02Hi\x12\x09\x0a\x05Alice\x10\x1e");
```

To write a stream of messages to a file or socket, wrap the output in a `BufWriter` and use `finish_length_delimited`.
It prefixes each message with its length, so a reader can tell where one message ends and the next begins:

```rust
use std::io::{self, BufWriter, Write as _};

use piecemeal::ScratchWriter;
use protos::tutorial::PersonBuilder;

struct User {
    name: String,
    age: i32,
}

fn write_users(users: &[User], output: impl io::Write) -> io::Result<()> {
    let mut output = BufWriter::new(output);
    let mut scratch = ScratchWriter::with_capacity(1024);
    for user in users {
        let mut person = PersonBuilder::new(&mut scratch);
        person.name(&user.name)?.age(user.age)?;
        person.finish_length_delimited(&mut output)?;
    }
    output.flush()
}
```

Repeated fields, maps, enums, and oneofs work the same way:

```rust
post.tags(|tags| tags.add_many(["rust", "protobuf"]))?            // repeated string
    .metadata(|entries| entries.write_entry("lang", "en"))?       // map<string, string>
    .status(PostStatus::PUBLISHED)?                               // enum
    .featured_media(|media| media.image_url("cover.jpg"))?;       // oneof
```

To learn more:

- The [tutorial](https://docs.rs/piecemeal/latest/piecemeal/docs/index.html) covers every kind of field, error
  handling and rollback, streaming, and the generated code. Every example in it is tested.
- The [`examples`][repo-examples] crate is a complete project. It encodes metrics from application data types, using
  nested messages, repeated and packed fields, maps with message values, an enum, and a oneof, and it streams
  length-delimited messages to a file.
- The [`piecemeal-build` docs](https://docs.rs/piecemeal-build) list every code generation option, and explain how
  `.proto` names become Rust names.

## When to use piecemeal (and when to use prost)

[`prost`](https://crates.io/crates/prost) generates a Rust struct for each message, and encodes and decodes those
structs. `piecemeal` generates builders that write the wire format directly from your data. Use `piecemeal` when:

- **You only need to encode.** For example, you're sending telemetry, logs, or metrics to a backend, or writing a
  Protocol Buffers export format.
- **Your data already lives in your own types**, and converting it into message structs means cloning strings,
  collecting iterators into `Vec`s, and boxing nested messages for every message you send. With `piecemeal`, the only
  allocation is the scratch buffer, which you reuse for every message. In this repository's
  [benchmarks][repo-piecemeal-bench], building and encoding realistic messages is several times faster with `piecemeal`
  than building `prost` structs and encoding them.
- **You want to write a large or unbounded sequence** of messages to a file or socket, one at a time.

Use `prost` (or another full Protocol Buffers library) when:

- **You need to decode messages**, or to pass messages around as values (to inspect, modify, or compare them, or to use
  them with `tonic` or other crates built on `prost` types). `piecemeal` has no message types to hold.
- **Your data is already in `prost` structs.** Encoding existing structs with `prost` is fast, and there is nothing to
  gain from switching.

Know these limits when choosing:

- **The whole top-level message is buffered.** Every embedded message is prefixed with its length, and that length
  isn't known until the message is finished. So a builder encodes into a `ScratchWriter`, and `finish` copies the result
  to your output, inserting the lengths. The encoded top-level message is therefore held in memory, and copied twice.
  `piecemeal` saves the memory and allocations of an intermediate struct representation, but it does not bound memory
  use within a single message. To stream data that doesn't fit in memory, write it as many smaller top-level messages,
  for example with `finish_length_delimited`.
- **Fields are written in the order you call their methods**, and only when you call them, even with a default value
  such as `0` or `""`. This is valid Protocol Buffers, but it may not be byte-for-byte identical to what `prost` or
  `protoc` produce for the same data. Required fields (`proto2`) aren't checked.

## Supported Protocol Buffers features

| Feature                                                  | Support                                               |
|----------------------------------------------------------|-------------------------------------------------------|
| `proto2` and `proto3` syntax                             | Supported                                             |
| Every scalar type (`int32` … `bytes`)                    | Supported                                             |
| Nested, imported, and recursive messages                 | Supported                                             |
| Enums (open and closed, `allow_alias`)                   | Supported                                             |
| Repeated fields, packed and unpacked (`[packed = …]`)    | Supported; packed by default in `proto3`              |
| Maps with scalar, enum, or message values                | Supported                                             |
| `oneof`                                                  | Supported                                             |
| `optional` (`proto2` and `proto3`) and `required`        | Supported; `required` fields aren't checked           |
| `[default = …]`                                          | Validated; applied by decoders when a field is unset  |
| Well-known types (`google.protobuf.Timestamp`, …)        | Not built in: add their `.proto` files to your inputs |
| Extensions (`extend`)                                    | Parsed and ignored                                    |
| Services                                                 | Parsed and ignored                                    |
| Editions (`edition = "2023"`) and groups                 | Rejected with an error by `piecemeal-build`           |
| Deserialization                                          | Not supported                                         |

The generated encoding is tested against `prost`, with a conformance suite, byte-exact tests of edge-case values, and
property tests over randomly generated messages (see [`piecemeal-conformance`][repo-piecemeal-conformance]). The
`.proto` parser and the code generator are fuzzed.

## Version compatibility

Generated code relies on `piecemeal` internals that aren't part of its public API, so `piecemeal` and `piecemeal-build`
are released together, with the same version. **Always use the same version of both**, and upgrade them together.
`piecemeal-build` depends on the exact matching version of `piecemeal`, so Cargo refuses to mix versions. Generated
code also checks the version of `piecemeal` it is compiled against. If the code was generated by an incompatible version
of `piecemeal-build`, it fails to compile, with an error saying which versions to use.

As usual for `0.x` crates, a minor release (`0.1` to `0.2`) may contain breaking changes, and a patch release (`0.1.0`
to `0.1.1`) won't. See the [changelog][repo-changelog].

## Minimum supported Rust version

The minimum supported Rust version (MSRV) of `piecemeal` and `piecemeal-build` is **1.88**. Raising it is not
considered a breaking change, but it only happens in a minor release.

## Development

See [CONTRIBUTING.md][repo-contributing] for how to set up the tools (with [mise](https://mise.jdx.dev/)), the layout of
the repository, running the tests, benchmarks, and fuzzers, and regenerating the tutorial's generated code. To report a
security issue, see [SECURITY.md][repo-security].

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE][repo-license-apache] or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT][repo-license-mit] or <https://opensource.org/licenses/MIT>)

at your option.

Substantial portions of `piecemeal-build` are derived from [quick-protobuf](https://github.com/tafia/quick-protobuf),
which is licensed under the MIT license: see [LICENSE-quick-protobuf][repo-license-quick-protobuf].

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

[repo-examples]: https://github.com/tobz/piecemeal/tree/main/examples
[repo-piecemeal-bench]: https://github.com/tobz/piecemeal/tree/main/piecemeal-bench
[repo-piecemeal-conformance]: https://github.com/tobz/piecemeal/tree/main/piecemeal-conformance
[repo-changelog]: https://github.com/tobz/piecemeal/blob/main/CHANGELOG.md
[repo-contributing]: https://github.com/tobz/piecemeal/blob/main/CONTRIBUTING.md
[repo-security]: https://github.com/tobz/piecemeal/blob/main/SECURITY.md
[repo-license-apache]: https://github.com/tobz/piecemeal/blob/main/LICENSE-APACHE
[repo-license-mit]: https://github.com/tobz/piecemeal/blob/main/LICENSE-MIT
[repo-license-quick-protobuf]: https://github.com/tobz/piecemeal/blob/main/LICENSE-quick-protobuf
