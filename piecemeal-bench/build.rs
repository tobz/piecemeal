use std::path::PathBuf;

use piecemeal_build::ConfigBuilder;

const PROTOS: &[&str] = &["protos/metrics.proto", "protos/workloads.proto"];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by Cargo"));

    // piecemeal builders. `piecemeal-build` prints `cargo:rerun-if-changed` for every `.proto` file it reads.
    ConfigBuilder::new()
        .input_files(PROTOS)
        .output_dir(out_dir.join("piecemeal"))
        .include_paths(&["protos"])
        .compile()
        .expect("failed to generate piecemeal builders");

    // prost structs, with prost's defaults (`Vec<u8>` for `bytes`, `HashMap` for maps), as most users would have.
    // `prost-build` also prints `cargo:rerun-if-changed` for the files it reads.
    let prost_out = out_dir.join("prost");
    std::fs::create_dir_all(&prost_out).expect("failed to create prost output directory");
    prost_build::Config::new()
        .out_dir(&prost_out)
        .compile_protos(PROTOS, &["protos"])
        .expect("failed to generate prost structs");
}
