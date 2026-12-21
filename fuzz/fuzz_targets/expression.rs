//! Any text as an expression: see [`taktsim_fuzz::expression`].

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| taktsim_fuzz::expression(data));
