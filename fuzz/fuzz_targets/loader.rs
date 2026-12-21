//! Any bytes as a model file: see [`taktsim_fuzz::loader`].

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| taktsim_fuzz::loader(data));
