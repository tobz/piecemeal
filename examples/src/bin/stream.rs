//! Streams many metric series to a file, as length-delimited `MetricSeries` messages, then reads the file back and
//! checks how many messages it contains.
//!
//! Run with `cargo run -p examples --bin stream [PATH] [COUNT]`. The file defaults to `metrics.pb` in the system's
//! temporary directory, and the count to 10000.

use std::{env, fs::File, io, path::PathBuf};

use examples::{sample_series, split_length_delimited, write_series_stream};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("metrics.pb"));
    let count = match args.next() {
        Some(count) => count
            .to_str()
            .and_then(|count| count.parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "COUNT must be a number"))?,
        None => 10_000,
    };

    // The series are generated lazily, and only one is held in memory (encoded) at a time.
    let written = write_series_stream(sample_series(count), File::create(&path)?)?;

    let contents = std::fs::read(&path)?;
    let messages = split_length_delimited(&contents)?;
    assert_eq!(messages.len(), written);
    println!(
        "wrote {written} length-delimited MetricSeries messages ({} bytes) to {}",
        contents.len(),
        path.display()
    );
    Ok(())
}
