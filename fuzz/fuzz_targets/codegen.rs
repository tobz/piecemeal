//! Feeds arbitrary input through the whole code generation pipeline (parsing, type resolution, validation, and code
//! generation), which must return an error (rather than panic) for invalid input.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let input = String::from_utf8_lossy(data);
    let _ = piecemeal_build::__fuzz::codegen(&input);
});
