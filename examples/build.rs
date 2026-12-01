fn main() -> Result<(), piecemeal_build::Error> {
    // Generates `$OUT_DIR/protos/mod.rs` (and a file per package), and tells Cargo to rerun this build script when any
    // `.proto` file it reads changes.
    piecemeal_build::ConfigBuilder::new()
        .input_files(&["protos/metrics.proto"])
        .include_paths(&["protos"])
        .cargo_output_dir("protos")?
        .compile()
}
