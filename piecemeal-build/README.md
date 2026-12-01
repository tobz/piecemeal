# piecemeal-build

Code generator for [`piecemeal`](https://crates.io/crates/piecemeal): reads `.proto` files and generates incremental
Protocol Buffers message builders. You run it from your crate's `build.rs`.

`piecemeal-build` parses `.proto` files itself, so it **does not** require `protoc`.

## Usage

```toml
[dependencies]
piecemeal = "0.1"

[build-dependencies]
piecemeal-build = "0.1"
```

Keep `piecemeal` and `piecemeal-build` on the **same version**. The generated code depends on `piecemeal` internals,
and the two crates are released in lockstep.

```rust,no_run
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    piecemeal_build::ConfigBuilder::new()
        .input_files(&["protos/metrics.proto"])
        .include_paths(&["protos"])
        // Generated code goes to `$OUT_DIR/protos` (or `$OUT_DIR` itself, without this line).
        .cargo_output_dir("protos")?
        .compile()?;
    Ok(())
}
```

```rust,ignore
// src/lib.rs
pub mod protos {
    include!(concat!(env!("OUT_DIR"), "/protos/mod.rs"));
}
```

`compile` tells Cargo to rerun the build script when any `.proto` file it read changes, and owns its output
directory: the output is deterministic (the same inputs always produce the same files, and unchanged files aren't
rewritten), and generated files that are no longer generated are deleted.

See the [`piecemeal-build` docs](https://docs.rs/piecemeal-build) for the full configuration reference, and the
[`piecemeal` tutorial](https://docs.rs/piecemeal/latest/piecemeal/docs/) for how to use the generated builders.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
Portions are derived from [quick-protobuf](https://github.com/tafia/quick-protobuf) (MIT; see
[LICENSE-quick-protobuf](LICENSE-quick-protobuf)).
