//! Feeds arbitrary input to the `.proto` parser, which must return an error (rather than panic) for invalid input.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Inputs that aren't UTF-8 are still useful (as they're mostly valid), so they're parsed lossily rather than
    // discarded.
    let input = String::from_utf8_lossy(data);
    let _ = piecemeal_build::__fuzz::parse(&input);
});
