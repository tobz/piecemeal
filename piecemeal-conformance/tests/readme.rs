//! Checks that the code in the repository's `README.md` is tested.
//!
//! The README's code blocks can't be doctests themselves: the generated code they use only exists in a crate with a
//! build script. Instead, every `rust`, `proto`, and `toml` block in the README must be a contiguous excerpt of a code
//! block in the `piecemeal` crate documentation (`piecemeal/src/lib.rs`), ignoring hidden (`# `) lines, where the
//! doctests run against the tutorial's generated code.

use std::{fs, path::Path};

/// A fenced code block: its info string (such as `rust` or `ignore`), and its contents.
struct Block {
    info: String,
    code: String,
}

fn code_blocks<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut current: Option<(String, Vec<&str>)> = None;
    for line in lines {
        match (&mut current, line.strip_prefix("```")) {
            (None, Some(info)) => current = Some((info.trim().to_string(), Vec::new())),
            (Some(_), Some("")) => {
                let (info, lines) = current.take().unwrap();
                blocks.push(Block {
                    info,
                    code: lines.join("\n"),
                });
            }
            (Some((_, lines)), _) => lines.push(line),
            (None, None) => {}
        }
    }
    assert!(current.is_none(), "unterminated code block");
    blocks
}

fn is_rust(info: &str) -> bool {
    let first = info.split(',').next().unwrap_or("");
    matches!(
        first,
        "" | "rust" | "ignore" | "no_run" | "compile_fail" | "should_panic"
    )
}

/// Removes rustdoc's hidden lines (`# ...`) from a Rust code block.
fn without_hidden_lines(code: &str) -> String {
    code.lines()
        .filter(|line| {
            let line = line.trim_start();
            line != "#" && !line.starts_with("# ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn readme_code_matches_tested_crate_docs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let readme = fs::read_to_string(root.join("README.md"))
        .unwrap()
        .replace("\r\n", "\n");
    let lib = fs::read_to_string(root.join("piecemeal/src/lib.rs"))
        .unwrap()
        .replace("\r\n", "\n");

    let doc_lines = lib.lines().filter_map(|line| {
        let line = line.strip_prefix("//!")?;
        Some(line.strip_prefix(' ').unwrap_or(line))
    });
    let doc_blocks: Vec<String> = code_blocks(doc_lines)
        .into_iter()
        .map(|block| {
            if is_rust(&block.info) {
                without_hidden_lines(&block.code)
            } else {
                block.code
            }
        })
        .collect();

    let readme_blocks: Vec<Block> = code_blocks(readme.lines())
        .into_iter()
        .filter(|block| matches!(block.info.as_str(), "rust" | "proto" | "toml"))
        .collect();
    assert!(
        readme_blocks.len() >= 5,
        "expected the README's quick start to have code blocks"
    );

    for block in readme_blocks {
        assert!(
            doc_blocks.iter().any(|doc| doc.contains(&block.code)),
            "this `{}` block in README.md doesn't match any code block in piecemeal/src/lib.rs, so it isn't tested. \
             Copy it from (or add it to) the crate documentation:\n\n{}",
            block.info,
            block.code
        );
    }
}
