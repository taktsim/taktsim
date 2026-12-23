//! Any bytes as a trace, and inside an intact chunk: see
//! [`taktsim_fuzz::trace`].

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| taktsim_fuzz::trace(data));
