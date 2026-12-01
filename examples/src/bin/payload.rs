//! Encodes a batch of metric series as a single `MetricPayload` message, and prints it as hex.
//!
//! Run with `cargo run -p examples --bin payload`. With `--raw`, the encoded bytes are written to stdout instead, so
//! they can be decoded with `protoc`:
//!
//! ```sh
//! cargo run -p examples --bin payload -- --raw | protoc --decode=metrics.v1.MetricPayload -I examples/protos metrics.proto
//! ```

use std::io::{self, Write as _};

use examples::{sample_series, sample_services, write_payload};
use piecemeal::ScratchWriter;

fn main() -> io::Result<()> {
    let raw = std::env::args().skip(1).any(|arg| arg == "--raw");
    let series: Vec<_> = sample_series(3).collect();
    let services = sample_services();

    // The scratch writer holds the payload while it's being built. Reuse it for every payload you encode.
    let mut scratch = ScratchWriter::with_capacity(1024);
    let mut output = Vec::new();
    write_payload(&mut scratch, &series, &services, &mut output)?;

    if raw {
        let mut stdout = io::stdout().lock();
        stdout.write_all(&output)?;
        return stdout.flush();
    }

    println!(
        "encoded {} series into a {}-byte MetricPayload:",
        series.len(),
        output.len()
    );
    for line in output.chunks(32) {
        let hex: Vec<String> = line.iter().map(|byte| format!("{byte:02x}")).collect();
        println!("  {}", hex.join(" "));
    }
    println!(
        "(run with `--raw` to write the bytes to stdout instead, for example to pipe into `protoc --decode`)"
    );
    Ok(())
}
