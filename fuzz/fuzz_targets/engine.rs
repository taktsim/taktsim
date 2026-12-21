//! Any model that loads, run: see [`taktsim_fuzz::engine`].

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| taktsim_fuzz::engine(data));
