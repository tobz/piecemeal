//! Checks that generated code compiles cleanly in a crate with strict lints.
//!
//! Generated code is included both in a public module (where `missing_docs` and `missing_debug_implementations` apply
//! to it) and in a private one (where `unreachable_pub` does), and its `mod.rs` files are included with `include!`, as
//! recommended. Any warning in either fails the build, and so this test (clippy lints are checked by `cargo clippy`,
//! which the CI runs with `-D warnings`).
//!
//! Lints that generated code doesn't need to allow are forbidden, which makes allowing them an error, so that generated
//! code can be used in crates that forbid them.

#![forbid(
    missing_docs,
    missing_debug_implementations,
    unused_results,
    rust_2018_idioms,
    single_use_lifetimes,
    unused_lifetimes,
    unsafe_code
)]
#![deny(warnings, unreachable_pub, unused_qualifications)]
#![deny(clippy::all, clippy::pedantic, clippy::nursery)]
// Common restriction lints, which generated code allows (as the group).
#![deny(
    clippy::absolute_paths,
    clippy::std_instead_of_core,
    clippy::missing_docs_in_private_items,
    clippy::missing_inline_in_public_items,
    clippy::exhaustive_structs,
    clippy::exhaustive_enums,
    clippy::single_char_lifetime_names,
    clippy::min_ident_chars,
    clippy::implicit_return,
    clippy::question_mark_used,
    clippy::as_conversions
)]

/// The generated code, in a public module.
pub mod public_protos {
    include!(concat!(env!("OUT_DIR"), "/protos/piecemeal/mod.rs"));
}

/// The generated code, in a private module.
mod private_protos {
    include!(concat!(env!("OUT_DIR"), "/protos/piecemeal/mod.rs"));
}

#[test]
fn generated_code_compiles_with_strict_lints() {
    let mut scratch = piecemeal::ScratchWriter::new(Vec::new());
    let mut output = Vec::new();

    let mut builder = public_protos::edge_cases::doc_comments::DocumentedBuilder::new(&mut scratch);
    let _ = builder.scalar(1).unwrap();
    builder.finish(&mut output).unwrap();

    let mut builder =
        private_protos::edge_cases::doc_comments::DocumentedBuilder::new(&mut scratch);
    let _ = builder.scalar(1).unwrap();
    output.clear();
    builder.finish(&mut output).unwrap();
    assert_eq!(output, [0x08, 0x01]);
}
