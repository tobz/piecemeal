//! Entry points for the fuzz targets in `fuzz/`.
//!
//! This module is only available with the `__fuzz` feature, and is not part of the public API.

use std::path::Path;

use crate::errors::Error;
use crate::parser::parse_proto_file;
use crate::types::ImportContext;

const FILE_NAME: &str = "fuzz.proto";

/// Parses `input` as the contents of a `.proto` file.
///
/// # Errors
///
/// Returns an error if `input` isn't a valid `.proto` file.
pub fn parse(input: &str) -> Result<(), Error> {
    parse_proto_file(input, Path::new(FILE_NAME)).map(|_| ())
}

/// Parses `input` as the contents of a `.proto` file, and runs it through the same pipeline as
/// [`ConfigBuilder::compile`](crate::ConfigBuilder::compile) (type resolution, validation, and code generation),
/// returning the generated code.
///
/// Nothing is read from or written to the filesystem: any imports are ignored (so types from them can't be resolved).
///
/// # Errors
///
/// Returns an error if `input` isn't a valid `.proto` file, or code can't be generated for it.
pub fn codegen(input: &str) -> Result<Option<String>, Error> {
    let path = Path::new(FILE_NAME);
    let mut descriptor = parse_proto_file(input, path)?;
    descriptor.import_paths.clear();
    // As in `ConfigBuilder::compile`, files are prepared as imports, and resolved and validated afterwards.
    let mut descriptor = descriptor.prepare(path, &[], true, &mut ImportContext::default())?;

    descriptor.resolve_types()?;
    descriptor.set_defaults()?;
    descriptor.sanity_checks()?;
    descriptor.sanitize_names();
    descriptor.check_generated_names(&[])?;
    descriptor.generate(&[FILE_NAME], "::piecemeal")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    #[test]
    fn codegen_generates_code() {
        let code = codegen(
            r#"
            syntax = "proto3";
            package fuzz.test;
            import "other.proto";
            enum Color { RED = 0; }
            message Node {
                Color color = 1;
                repeated Node children = 2;
                map<string, int32> counts = 3;
                oneof value { string text = 4; Node child = 5; }
            }
            "#,
        )
        .unwrap()
        .unwrap();
        assert!(code.contains("pub struct NodeBuilder"), "{code}");
    }

    #[test]
    fn codegen_reports_errors() {
        assert!(matches!(parse("message {"), Err(Error::Parse { .. })));
        assert!(codegen("message A { B b = 1; }").is_err());
        assert!(codegen("message A { int32 a = 1; int32 b = 1; }").is_err());
    }

    fn proto_files(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                proto_files(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "proto") {
                files.push(path);
            }
        }
    }

    /// The fuzzing corpora are seeded with the conformance test files, so they shouldn't cause panics either (and if
    /// they do, they're easier to debug here).
    #[test]
    fn conformance_protos_do_not_panic() {
        // The conformance tests aren't part of the published crate.
        let Some(dir) = crate::conformance_protos_dir() else {
            return;
        };
        let mut files = Vec::new();
        proto_files(&dir, &mut files);
        assert!(!files.is_empty());
        for file in files {
            let input = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
            let _ = parse(&input);
            let _ = codegen(&input);
        }
    }
}
