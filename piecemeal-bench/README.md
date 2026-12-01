# piecemeal-bench

Benchmarks comparing `piecemeal` against [`prost`](https://crates.io/crates/prost) when encoding realistic messages.
This crate is not published.

Each workload in [`src/lib.rs`](src/lib.rs) starts from the same application-side data, meaning borrowed values already
in memory such as `String`s, `Vec`s and slices. It then encodes that data in four ways:

| Variant | What is measured |
|---|---|
| `prost/build+encode_to_vec` | Build the `prost` structs from the data (cloning strings, collecting maps, boxing nested messages), then call `encode_to_vec`, which allocates a fresh, exactly-sized `Vec`. |
| `prost/build+encode_reused` | Build the `prost` structs, then `encode` into a cleared `Vec` that is reused across iterations. |
| `prost/encode_reused` | Only `encode` `prost` structs that were built beforehand into a reused `Vec`. This is a lower bound for `prost` when the structs exist anyway. It leaves out the cost of building them, which every other variant includes. |
| `piecemeal/build+finish_reused` | Write the data directly through the generated builders into a reused `ScratchWriter`, then finish into a reused, cleared `Vec`. |

The tests in `src/lib.rs` check that, for every workload, the `piecemeal` encoding decodes (with `prost`) to the same
message that `prost` builds and has the same encoded length. For workloads without maps, they also check that the two
encodings are byte-for-byte identical.

## Workloads

| Workload | Shape | Encoded size |
|---|---|---|
| `metrics` | A Datadog Agent `MetricPayload` (from `piecemeal-conformance/protos/real_world/agent_payload.proto`), with 100 series. Each series has 1 resource, 8 tags, 10 points and origin metadata. | ≈ 40 KB |
| `tags` | 64 events, each with 32 `map<string, string>` entries. | ≈ 58 KB |
| `deep` | A chain of 32 nested messages. | ≈ 460 B |
| `blob` | One 1 MiB `bytes` field, plus a name and a checksum. | ≈ 1 MiB |
| `packed` | Three packed repeated fields (`uint32`, `sint64`, `int32`), each with 4096 small values that encode as one- or two-byte varints. | ≈ 16.5 KB |

## Results

Measured with `cargo bench -p piecemeal-bench -- --warm-up-time 1 --measurement-time 3`. Each value is the criterion
point estimate (median of the bootstrap), and lower is better. The last column compares piecemeal with
`prost/build+encode_reused`, which is the closest like-for-like `prost` variant.

| Workload | prost build+encode_to_vec | prost build+encode_reused | prost encode_reused (prebuilt) | piecemeal build+finish_reused | Speedup vs prost build+encode_reused |
|---|---:|---:|---:|---:|---:|
| `metrics` | 85.7 µs | 91.9 µs | 40.2 µs | **32.1 µs** | 2.9x |
| `tags` | 261.9 µs | 263.8 µs | 73.3 µs | **36.0 µs** | 7.3x |
| `deep` | 4.58 µs | 4.52 µs | 3.25 µs | **0.72 µs** | 6.3x |
| `blob` | 958 µs | 56.0 µs | **20.4 µs** | 48.7 µs | 1.15x |
| `packed` | 76.5 µs | 77.3 µs | 75.1 µs | **17.7 µs** | 4.4x |

How to read the results:

- **Building the `prost` structs is most of `prost`'s cost** for string- and message-heavy payloads. In `tags`,
  building the `HashMap`s takes about 72% of the time. `piecemeal` skips that step entirely.
- **`piecemeal` beats `prost` on these workloads even when the `prost` structs already exist**, with one exception,
  `blob`. A likely cause is that `prost` computes `encoded_len` for every nested message (and, for `packed`, every
  value) before writing it. `piecemeal` writes each value once and fills in the lengths when the message is finished.
- **Large `bytes` fields are where `piecemeal`'s design costs something.** `piecemeal` copies the 1 MiB payload twice:
  once into the scratch buffer, then again into the output. `prost/encode_reused` copies it only once. Building the
  `prost` struct costs `prost` its own extra copy, so `prost/build+encode_reused` and `piecemeal` end up close.
  `prost/build+encode_to_vec` is much slower because it allocates, page-faults and frees a fresh 1 MiB `Vec` on every
  iteration.

### Caveats

- These numbers come from a single laptop: an AMD Ryzen 7 5700U (8 cores / 16 threads, Zen 2, mobile, with turbo and
  power management enabled), on Linux 6.8, with Rust 1.97.1. Versions were `prost` 0.14 and criterion 0.8, and the
  build used the default `bench` profile (no LTO, no `target-cpu=native`). Runs were short (1 s warm-up, 3 s
  measurement), and no CPU isolation or frequency pinning was used.
- Treat the results as relative, not absolute. Differences of a few percent between runs are normal on this machine.
  `blob` is memory-bandwidth-bound and varies by around ±10% from run to run.
- The results are sensitive to code layout. During development, a change that left the `packed` encoding loops'
  machine code untouched still moved `packed` by about 9%, because it shifted where those loops landed in memory. With
  `RUSTFLAGS="-C llvm-args=-align-loops=64"`, the difference disappeared. Confirm small differences with forced loop
  alignment before trusting them.
- `prost` is used with its defaults: `Vec<u8>` for `bytes` and `HashMap` for maps. With `bytes::Bytes` (via
  `prost_build::Config::bytes`), building a `blob` message would not need to copy the payload.

## Running

```bash
# All benchmarks (runtime micro-benchmarks and this comparison); extra arguments go to criterion:
mise run bench -- --warm-up-time 1 --measurement-time 3

# Just this comparison, or a single workload:
cargo bench -p piecemeal-bench
cargo bench -p piecemeal-bench -- tags/
```

Criterion's HTML reports are written to `target/criterion/`.

The runtime micro-benchmarks (`piecemeal/benches/`) cover varint and fixed-width encoding (`intrinsics`), and
`ScratchWriter` itself (`scratch`): tracking nested and sibling messages, finishing into a `Vec` or `io::sink()`, and
reusing a writer versus allocating a new one for each message.
