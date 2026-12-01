//! Benchmarks for `ScratchWriter`: tracking embedded messages, finishing, and reuse.
//!
//! These drive the scratch writer through the same `__private` entry points that generated builders use, so they measure
//! the runtime's overhead independently of any particular generated message.

use std::{hint::black_box, io};

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use piecemeal::{
    __private::{
        Bytes, Varint, finish, finish_length_delimited, write_field, write_message_field,
        write_repeated,
    },
    ScratchWriter,
};

/// Writes `depth` messages, each nested inside the previous one, with a single varint field in each.
fn write_nested(w: &mut ScratchWriter<Vec<u8>>, depth: usize) -> io::Result<()> {
    if depth == 0 {
        return Ok(());
    }
    write_field::<Varint<u64>, _, _>(w, 1, &(depth as u64))?;
    write_message_field(w, 2, |w| write_nested(w, depth - 1))
}

/// Writes `count` sibling embedded messages, each with two varint fields.
fn write_siblings(w: &mut ScratchWriter<Vec<u8>>, count: usize) -> io::Result<()> {
    for i in 0..count {
        write_message_field(w, 1, |w| {
            write_field::<Varint<u64>, _, _>(w, 1, &(i as u64))?;
            write_field::<Varint<u64>, _, _>(w, 2, &1_700_000_000u64)
        })?;
    }
    Ok(())
}

/// A flat message: a mix of scalars and a packed repeated field, but no embedded messages (and so no length markers
/// beyond the packed field's).
fn write_flat(w: &mut ScratchWriter<Vec<u8>>, values: &[u64]) -> io::Result<()> {
    write_field::<Varint<u64>, _, _>(w, 1, &42u64)?;
    write_field::<Bytes, [u8], _>(w, 2, b"some-host.example.com")?;
    write_repeated::<_, Varint<u64>, _>(w, 3, true, |r| r.add_many(values.iter().copied()))
}

fn bench_track_nested(c: &mut Criterion) {
    let mut group = c.benchmark_group("scratch/track_nested");
    for depth in [1usize, 8, 32, 128] {
        group.bench_with_input(BenchmarkId::from_parameter(depth), &depth, |b, &depth| {
            let mut w = ScratchWriter::with_capacity(4096);
            b.iter(|| {
                write_nested(&mut w, black_box(depth)).unwrap();
                // Discard rather than finish, to isolate the cost of tracking.
                w.reset();
            })
        });
    }
    group.finish();
}

fn bench_track_siblings(c: &mut Criterion) {
    let mut group = c.benchmark_group("scratch/track_siblings");
    for count in [16usize, 256, 4096] {
        group.throughput(Throughput::Elements(count as u64));
        group.bench_with_input(BenchmarkId::from_parameter(count), &count, |b, &count| {
            let mut w = ScratchWriter::with_capacity(count * 16);
            b.iter(|| {
                write_siblings(&mut w, black_box(count)).unwrap();
                w.reset();
            })
        });
    }
    group.finish();
}

/// Measures only `finish`, by building the message in an untimed setup step.
fn bench_finish(c: &mut Criterion) {
    let mut group = c.benchmark_group("scratch/finish");

    type Build<'a> = Box<dyn Fn(&mut ScratchWriter<Vec<u8>>) -> io::Result<()> + 'a>;
    let values: Vec<u64> = (0..256).map(|i| i * 1000).collect();
    let cases: [(&str, Build<'_>); 3] = [
        ("nested_32", Box::new(|w| write_nested(w, 32))),
        ("siblings_256", Box::new(|w| write_siblings(w, 256))),
        ("flat_packed_256", Box::new(|w| write_flat(w, &values))),
    ];

    for (name, build) in &cases {
        let setup = || {
            let mut w = ScratchWriter::with_capacity(8192);
            build(&mut w).unwrap();
            w
        };

        let mut out = Vec::with_capacity(8192);
        group.bench_function(BenchmarkId::new("vec", *name), |b| {
            b.iter_batched_ref(
                setup,
                |w| {
                    out.clear();
                    finish(w, &mut out).unwrap();
                },
                BatchSize::SmallInput,
            )
        });

        group.bench_function(BenchmarkId::new("vec_length_delimited", *name), |b| {
            b.iter_batched_ref(
                setup,
                |w| {
                    out.clear();
                    finish_length_delimited(w, &mut out).unwrap();
                },
                BatchSize::SmallInput,
            )
        });

        // `io::Sink` discards everything, so this is the cost of walking the length markers and issuing the writes,
        // without copying the bytes.
        group.bench_function(BenchmarkId::new("sink", *name), |b| {
            b.iter_batched_ref(
                setup,
                |w| finish(w, &mut io::sink()).unwrap(),
                BatchSize::SmallInput,
            )
        });
    }
    group.finish();
}

/// Compares reusing one scratch writer (and output buffer) for every message against allocating fresh ones.
fn bench_reuse(c: &mut Criterion) {
    let mut group = c.benchmark_group("scratch/reuse");
    let values: Vec<u64> = (0..64).map(|i| i * 1000).collect();

    let build = |w: &mut ScratchWriter<Vec<u8>>| -> io::Result<()> {
        write_flat(w, &values)?;
        write_siblings(w, 16)?;
        write_nested(w, 8)
    };

    group.bench_function("reused", |b| {
        let mut w = ScratchWriter::default();
        let mut out = Vec::new();
        b.iter(|| {
            build(&mut w).unwrap();
            out.clear();
            finish(&mut w, &mut out).unwrap();
            black_box(out.len())
        })
    });

    group.bench_function("fresh", |b| {
        b.iter(|| {
            let mut w = ScratchWriter::default();
            let mut out = Vec::new();
            build(&mut w).unwrap();
            finish(&mut w, &mut out).unwrap();
            black_box(out.len())
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_track_nested,
    bench_track_siblings,
    bench_finish,
    bench_reuse,
);
criterion_main!(benches);
