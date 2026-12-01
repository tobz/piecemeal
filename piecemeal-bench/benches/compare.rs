//! Compares encoding realistic messages with `prost` and with `piecemeal`.
//!
//! For each workload (see `piecemeal_bench::fixtures`), starting from the same application data:
//!
//! - `prost/build+encode_to_vec`: build the `prost` structs, then `encode_to_vec` (a fresh, exactly-sized `Vec`).
//! - `prost/build+encode_reused`: build the `prost` structs, then `encode` into a reused, cleared `Vec`.
//! - `prost/encode_reused`: only `encode` already-built `prost` structs into a reused `Vec`. This is a lower bound for
//!   `prost`, for when the structs exist anyway; it excludes the cost of building them.
//! - `piecemeal/build+finish_reused`: write the data through the builders into a reused `ScratchWriter`, then finish
//!   into a reused, cleared `Vec`.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use piecemeal::ScratchWriter;
use piecemeal_bench::{Workload, fixtures};
use prost::Message as _;

fn bench_workload<W: Workload>(c: &mut Criterion, workload: &W) {
    let encoded_len = workload.build_prost().encoded_len();

    let mut group = c.benchmark_group(W::NAME);
    group.throughput(Throughput::Bytes(encoded_len as u64));

    group.bench_function("prost/build+encode_to_vec", |b| {
        b.iter(|| black_box(workload).build_prost().encode_to_vec())
    });

    group.bench_function("prost/build+encode_reused", |b| {
        let mut out = Vec::with_capacity(encoded_len);
        b.iter(|| {
            out.clear();
            black_box(workload).build_prost().encode(&mut out).unwrap();
            black_box(out.len())
        })
    });

    group.bench_function("prost/encode_reused", |b| {
        let message = workload.build_prost();
        let mut out = Vec::with_capacity(encoded_len);
        b.iter(|| {
            out.clear();
            black_box(&message).encode(&mut out).unwrap();
            black_box(out.len())
        })
    });

    group.bench_function("piecemeal/build+finish_reused", |b| {
        let mut scratch = ScratchWriter::with_capacity(encoded_len);
        let mut out = Vec::with_capacity(encoded_len);
        b.iter(|| {
            out.clear();
            black_box(workload)
                .encode_piecemeal(&mut scratch, &mut out)
                .unwrap();
            black_box(out.len())
        })
    });

    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_workload(c, &fixtures::metrics());
    bench_workload(c, &fixtures::tags());
    bench_workload(c, &fixtures::deep());
    bench_workload(c, &fixtures::blob());
    bench_workload(c, &fixtures::packed());
}

criterion_group!(compare, benches);
criterion_main!(compare);
