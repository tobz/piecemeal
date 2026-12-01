//! Workloads for comparing `piecemeal` against `prost`.
//!
//! Each [`Workload`] starts from the same application-side data (the kind of borrowed, already-in-memory values a real
//! program would be encoding) and encodes it two ways:
//!
//! - with `prost`, by first building the generated owned structs (cloning strings, collecting maps, boxing nested
//!   messages) and then encoding them, and
//! - with `piecemeal`, by writing the data directly through the generated builders into a reused
//!   [`ScratchWriter`], and finishing into a reused output buffer.
//!
//! The tests below check that both produce messages that decode to the same value, so the benchmarks compare like
//! with like.

use std::io;

use piecemeal::ScratchWriter;

/// `piecemeal`-generated builders.
pub mod piecemeal_protos {
    include!(concat!(env!("OUT_DIR"), "/piecemeal/mod.rs"));
}

/// `prost`-generated structs.
#[allow(missing_docs, clippy::all, clippy::pedantic)]
pub mod prost_protos {
    /// The `metrics` package.
    pub mod metrics {
        include!(concat!(env!("OUT_DIR"), "/prost/metrics.rs"));
    }

    /// The `workloads` package.
    pub mod workloads {
        include!(concat!(env!("OUT_DIR"), "/prost/workloads.rs"));
    }
}

use self::{piecemeal_protos as pm, prost_protos as pb};

/// A benchmark workload: some application data, and the two ways of encoding it.
pub trait Workload {
    /// A short name for the workload, used as the benchmark group name.
    const NAME: &'static str;

    /// The `prost` message type.
    type Prost: prost::Message + Default + PartialEq + std::fmt::Debug;

    /// Builds the `prost` message from the application data.
    fn build_prost(&self) -> Self::Prost;

    /// Encodes the application data with the `piecemeal` builders into `out`, using `scratch` as the scratch writer.
    ///
    /// # Errors
    ///
    /// Only if writing to the scratch writer or `out` fails, which can't happen for `Vec<u8>`.
    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()>;
}

/// A small, deterministic pseudo-random number generator (xorshift64*), so that fixtures are identical across runs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// --- Metrics -----------------------------------------------------------------------------------------------------

/// One metric series, as an application might hold it before encoding.
#[derive(Debug, Clone)]
pub struct Series {
    /// The metric name.
    pub metric: String,
    /// The host the metric was collected on.
    pub host: String,
    /// `key:value` tags.
    pub tags: Vec<String>,
    /// `(timestamp, value)` points.
    pub points: Vec<(i64, f64)>,
    /// The metric type (a `MetricType` value).
    pub kind: i32,
    /// The unit name.
    pub unit: &'static str,
    /// The source type name.
    pub source_type_name: &'static str,
    /// The sampling interval, in seconds.
    pub interval: i64,
    /// Origin metadata: `(product, category, service)`.
    pub origin: (u32, u32, u32),
}

/// A batch of metric series, shaped like a Datadog Agent `MetricPayload`.
#[derive(Debug, Clone)]
pub struct Metrics {
    /// The series in the payload.
    pub series: Vec<Series>,
}

impl Metrics {
    /// Creates a payload with `series` series, each with 8 tags and `points` points.
    #[must_use]
    pub fn new(series: usize, points: usize) -> Self {
        let mut rng = Rng(0x5EED_0001);
        let series = (0..series)
            .map(|i| Series {
                metric: format!("app.request.latency.p{}", i % 100),
                host: format!("host-{:04}.us-east-1.example.com", rng.below(1000)),
                tags: (0..8)
                    .map(|t| format!("tag{t}:value-{}", rng.below(10_000)))
                    .collect(),
                points: (0..points)
                    .map(|p| {
                        (
                            1_700_000_000 + p as i64 * 10,
                            rng.below(1_000_000) as f64 / 7.0,
                        )
                    })
                    .collect(),
                kind: 3,
                unit: "millisecond",
                source_type_name: "System",
                interval: 10,
                origin: (10, 11, 12),
            })
            .collect();
        Self { series }
    }
}

impl Workload for Metrics {
    const NAME: &'static str = "metrics";
    type Prost = pb::metrics::MetricPayload;

    fn build_prost(&self) -> Self::Prost {
        use pb::metrics::{
            Metadata, Origin,
            metric_payload::{MetricPoint, MetricSeries, Resource},
        };

        pb::metrics::MetricPayload {
            series: self
                .series
                .iter()
                .map(|s| MetricSeries {
                    resources: vec![Resource {
                        r#type: "host".to_owned(),
                        name: s.host.clone(),
                    }],
                    metric: s.metric.clone(),
                    tags: s.tags.clone(),
                    points: s
                        .points
                        .iter()
                        .map(|&(timestamp, value)| MetricPoint { value, timestamp })
                        .collect(),
                    r#type: s.kind,
                    unit: s.unit.to_owned(),
                    source_type_name: s.source_type_name.to_owned(),
                    interval: s.interval,
                    metadata: Some(Metadata {
                        origin: Some(Origin {
                            origin_product: s.origin.0,
                            origin_category: s.origin.1,
                            origin_service: s.origin.2,
                        }),
                    }),
                })
                .collect(),
        }
    }

    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut payload = pm::metrics::MetricPayloadBuilder::new(scratch);
        for s in &self.series {
            payload.add_series(|series| {
                series
                    .add_resources(|r| {
                        r.r#type("host")?.name(&s.host)?;
                        Ok(())
                    })?
                    .metric(&s.metric)?
                    .tags(|tags| tags.add_many(&s.tags))?;
                for &(timestamp, value) in &s.points {
                    series.add_points(|p| {
                        p.value(value)?.timestamp(timestamp)?;
                        Ok(())
                    })?;
                }
                series
                    .r#type(s.kind)?
                    .unit(s.unit)?
                    .source_type_name(s.source_type_name)?
                    .interval(s.interval)?
                    .metadata(|m| {
                        m.origin(|o| {
                            o.origin_product(s.origin.0)?
                                .origin_category(s.origin.1)?
                                .origin_service(s.origin.2)?;
                            Ok(())
                        })?;
                        Ok(())
                    })?;
                Ok(())
            })?;
        }
        payload.finish(out)
    }
}

// --- Tags --------------------------------------------------------------------------------------------------------

/// An event with many tags.
#[derive(Debug, Clone)]
pub struct Event {
    /// The event name.
    pub name: String,
    /// The event timestamp.
    pub timestamp: i64,
    /// The event's tags, as key/value pairs with unique keys.
    pub tags: Vec<(String, String)>,
}

/// A batch of tag-heavy events, where most of the payload is `map<string, string>` entries.
#[derive(Debug, Clone)]
pub struct Tags {
    /// The events in the batch.
    pub events: Vec<Event>,
}

impl Tags {
    /// Creates a batch of `events` events, each with `tags` tags.
    #[must_use]
    pub fn new(events: usize, tags: usize) -> Self {
        let mut rng = Rng(0x5EED_0002);
        let events = (0..events)
            .map(|i| Event {
                name: format!("deploy.event.{i}"),
                timestamp: 1_700_000_000 + i as i64,
                tags: (0..tags)
                    .map(|t| {
                        (
                            format!("label.{t}"),
                            format!("value-{:x}", rng.below(1 << 32)),
                        )
                    })
                    .collect(),
            })
            .collect();
        Self { events }
    }
}

impl Workload for Tags {
    const NAME: &'static str = "tags";
    type Prost = pb::workloads::EventBatch;

    fn build_prost(&self) -> Self::Prost {
        pb::workloads::EventBatch {
            events: self
                .events
                .iter()
                .map(|e| pb::workloads::TaggedEvent {
                    name: e.name.clone(),
                    timestamp: e.timestamp,
                    tags: e.tags.iter().cloned().collect(),
                })
                .collect(),
        }
    }

    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut batch = pm::workloads::EventBatchBuilder::new(scratch);
        for e in &self.events {
            batch.add_events(|event| {
                event.name(&e.name)?.timestamp(e.timestamp)?.tags(|tags| {
                    for (k, v) in &e.tags {
                        tags.write_entry(k, v)?;
                    }
                    Ok(())
                })?;
                Ok(())
            })?;
        }
        batch.finish(out)
    }
}

// --- Deep nesting ------------------------------------------------------------------------------------------------

/// A chain of nested messages, one per label.
#[derive(Debug, Clone)]
pub struct Deep {
    /// The label of each message in the chain, outermost first.
    pub labels: Vec<String>,
}

impl Deep {
    /// Creates a chain of `depth` nested messages.
    #[must_use]
    pub fn new(depth: usize) -> Self {
        Self {
            labels: (0..depth).map(|d| format!("level-{d}")).collect(),
        }
    }
}

fn build_prost_node(labels: &[String], id: u64) -> pb::workloads::Node {
    pb::workloads::Node {
        id,
        label: labels[0].clone(),
        child: (labels.len() > 1).then(|| Box::new(build_prost_node(&labels[1..], id + 1))),
    }
}

fn write_piecemeal_node<S: piecemeal::ScratchBuffer>(
    node: &mut pm::workloads::NodeBuilder<'_, S>,
    labels: &[String],
    id: u64,
) -> io::Result<()> {
    node.id(id)?.label(&labels[0])?;
    if labels.len() > 1 {
        node.child(|child| write_piecemeal_node(child, &labels[1..], id + 1))?;
    }
    Ok(())
}

impl Workload for Deep {
    const NAME: &'static str = "deep";
    type Prost = pb::workloads::Node;

    fn build_prost(&self) -> Self::Prost {
        build_prost_node(&self.labels, 1)
    }

    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut node = pm::workloads::NodeBuilder::new(scratch);
        write_piecemeal_node(&mut node, &self.labels, 1)?;
        node.finish(out)
    }
}

// --- Large bytes -------------------------------------------------------------------------------------------------

/// A message dominated by one large `bytes` field.
#[derive(Debug, Clone)]
pub struct Blob {
    /// The blob's name.
    pub name: String,
    /// The blob's contents.
    pub data: Vec<u8>,
    /// A checksum of the contents.
    pub checksum: u64,
}

impl Blob {
    /// Creates a blob of `len` bytes.
    #[must_use]
    pub fn new(len: usize) -> Self {
        let mut rng = Rng(0x5EED_0003);
        let data: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        Self {
            name: "snapshot-0001.bin".to_owned(),
            checksum: data.iter().map(|&b| u64::from(b)).sum(),
            data,
        }
    }
}

impl Workload for Blob {
    const NAME: &'static str = "blob";
    type Prost = pb::workloads::Blob;

    fn build_prost(&self) -> Self::Prost {
        pb::workloads::Blob {
            name: self.name.clone(),
            data: self.data.clone(),
            checksum: self.checksum,
        }
    }

    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut blob = pm::workloads::BlobBuilder::new(scratch);
        blob.name(&self.name)?
            .data(&self.data)?
            .checksum(self.checksum)?;
        blob.finish(out)
    }
}

// --- Packed ints -------------------------------------------------------------------------------------------------

/// Many small integers, in packed repeated fields.
#[derive(Debug, Clone)]
pub struct Packed {
    /// Small unsigned counts (mostly one-byte varints).
    pub counts: Vec<u32>,
    /// Small signed deltas (zigzag-encoded, mostly one- or two-byte varints).
    pub deltas: Vec<i64>,
    /// Small signed levels (mostly one-byte varints).
    pub levels: Vec<i32>,
}

impl Packed {
    /// Creates `len` values for each of the three fields.
    #[must_use]
    pub fn new(len: usize) -> Self {
        let mut rng = Rng(0x5EED_0004);
        Self {
            counts: (0..len).map(|_| rng.below(200) as u32).collect(),
            deltas: (0..len).map(|_| rng.below(400) as i64 - 200).collect(),
            levels: (0..len).map(|_| rng.below(100) as i32).collect(),
        }
    }
}

impl Workload for Packed {
    const NAME: &'static str = "packed";
    type Prost = pb::workloads::Samples;

    fn build_prost(&self) -> Self::Prost {
        pb::workloads::Samples {
            counts: self.counts.clone(),
            deltas: self.deltas.clone(),
            levels: self.levels.clone(),
        }
    }

    fn encode_piecemeal(
        &self,
        scratch: &mut ScratchWriter<Vec<u8>>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut samples = pm::workloads::SamplesBuilder::new(scratch);
        samples
            .counts(|r| r.add_many(self.counts.iter().copied()))?
            .deltas(|r| r.add_many(self.deltas.iter().copied()))?
            .levels(|r| r.add_many(self.levels.iter().copied()))?;
        samples.finish(out)
    }
}

/// The workloads used by the benchmarks, at the sizes they are benchmarked at.
pub mod fixtures {
    use super::{Blob, Deep, Metrics, Packed, Tags};

    /// 100 series, each with 8 tags and 10 points.
    #[must_use]
    pub fn metrics() -> Metrics {
        Metrics::new(100, 10)
    }

    /// 64 events, each with 32 tags.
    #[must_use]
    pub fn tags() -> Tags {
        Tags::new(64, 32)
    }

    /// 32 levels of nested messages.
    #[must_use]
    pub fn deep() -> Deep {
        Deep::new(32)
    }

    /// A 1 MiB `bytes` field.
    #[must_use]
    pub fn blob() -> Blob {
        Blob::new(1 << 20)
    }

    /// 4096 values in each of three packed repeated fields.
    #[must_use]
    pub fn packed() -> Packed {
        Packed::new(4096)
    }
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    use super::*;

    /// Checks that `piecemeal`'s encoding decodes to the same message as `prost` builds, and that the two encodings
    /// have the same length (they're byte-for-byte identical, except for the order of map entries).
    fn check<W: Workload>(workload: &W) {
        let expected = workload.build_prost();

        let mut scratch = ScratchWriter::default();
        let mut out = Vec::new();
        // Twice, to check that reusing the scratch writer and output buffer works.
        for _ in 0..2 {
            out.clear();
            workload.encode_piecemeal(&mut scratch, &mut out).unwrap();
            let decoded = W::Prost::decode(out.as_slice()).unwrap();
            assert_eq!(decoded, expected, "{}", W::NAME);
            assert_eq!(out.len(), expected.encoded_len(), "{}", W::NAME);
        }
    }

    #[test]
    fn metrics() {
        check(&fixtures::metrics());
        // prost encodes the same bytes, as there are no maps.
        let workload = Metrics::new(3, 2);
        let mut out = Vec::new();
        workload
            .encode_piecemeal(&mut ScratchWriter::default(), &mut out)
            .unwrap();
        assert_eq!(out, workload.build_prost().encode_to_vec());
    }

    #[test]
    fn tags() {
        check(&fixtures::tags());
    }

    #[test]
    fn deep() {
        check(&fixtures::deep());
        let workload = fixtures::deep();
        let mut out = Vec::new();
        workload
            .encode_piecemeal(&mut ScratchWriter::default(), &mut out)
            .unwrap();
        assert_eq!(out, workload.build_prost().encode_to_vec());
    }

    #[test]
    fn blob() {
        check(&fixtures::blob());
    }

    #[test]
    fn packed() {
        check(&fixtures::packed());
        let workload = fixtures::packed();
        let mut out = Vec::new();
        workload
            .encode_piecemeal(&mut ScratchWriter::default(), &mut out)
            .unwrap();
        assert_eq!(out, workload.build_prost().encode_to_vec());
    }
}
