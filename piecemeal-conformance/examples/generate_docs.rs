//! Generate documentation example code.
//!
//! Run with `mise run codegen`, or `cargo run --package piecemeal-conformance --example generate_docs` from the
//! repository root.

fn main() {
    let output_dir = std::path::Path::new("piecemeal/src/docs/generated");

    // Ensure output directory exists
    std::fs::create_dir_all(output_dir).expect("failed to create output directory");

    piecemeal_build::ConfigBuilder::new()
        .input_files(&[
            "piecemeal/protos/docs/tutorial.proto",
            "piecemeal/protos/docs/blog.proto",
            "piecemeal/protos/docs/legacy.proto",
        ])
        .output_dir(output_dir)
        .include_paths(&["piecemeal/protos/docs"])
        .crate_path("crate")
        // `cargo run` sets `OUT_DIR` for crates with a build script, but this isn't one.
        .emit_rerun_if_changed(false)
        .compile()
        .expect("failed to compile proto files");

    println!(
        "Generated documentation examples to {}",
        output_dir.display()
    );
}
