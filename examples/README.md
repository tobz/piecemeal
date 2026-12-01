# examples

A small, complete project using `piecemeal` and `piecemeal-build`. It encodes metrics straight from the application's
own data types, without building intermediate message structs first. This crate is not published.

| File | What it shows |
|------|---------------|
| [`protos/metrics.proto`](protos/metrics.proto) | The schema, which uses nested messages, repeated (packed) fields, maps with string and message values, an enum, and a oneof. |
| [`build.rs`](build.rs) | Generating code with `piecemeal-build`. |
| [`src/lib.rs`](src/lib.rs) | Including the generated code, and writing every kind of field from application data with the generated builders (`encode_series`). |
| [`src/bin/payload.rs`](src/bin/payload.rs) | Encoding one `MetricPayload` message into a `Vec<u8>`. |
| [`src/bin/stream.rs`](src/bin/stream.rs) | Streaming many length-delimited `MetricSeries` messages to a file through a `BufWriter`, reusing a single `ScratchWriter`. |

```sh
cargo run -p examples --bin payload
cargo run -p examples --bin payload -- --raw | protoc --decode=metrics.v1.MetricPayload -I examples/protos metrics.proto
cargo run -p examples --bin stream -- /tmp/metrics.pb 10000
cargo test -p examples
```
