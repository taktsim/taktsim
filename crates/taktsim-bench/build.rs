//! Links the benchmarks of taktsim-bench without RELRO on Linux, so that
//! Callgrind always finds the benchmark functions (issue #91, ADR-0016).
//!
//! gungraun counts instructions from the entry of a benchmark function,
//! which Callgrind finds by its symbol name. Valgrind 3.22, the version the
//! bench workflow installs, reads the symbols of an executable only after it
//! has seen one mapping for each writable `PT_LOAD` segment. An executable
//! linked with RELRO has two: the RELRO data, and the data after it. When
//! the RELRO segment happens to end exactly on a page boundary, the two are
//! contiguous in memory and in the file, Valgrind maps them as one, waits
//! for a second mapping that never comes, and reads no symbols at all. Then
//! no benchmark function is ever entered, and every benchmark of that
//! executable measures 0 instructions, with no warning. Any change to the
//! code can move that boundary: an unrelated change in taktsim-components
//! (78252ac) did, and `instructions_line` measured 0 from then on.
//! Valgrind 3.24 reads the symbols of the same executable.
//!
//! Without RELRO an executable has one writable segment, whatever the sizes
//! of its sections, so the condition cannot arise. The flag changes where
//! the read-only-after-relocation data lies, not the code a benchmark runs:
//! the counts are the same instructions as before (checked under Valgrind
//! 3.22 on 78252ac: 18,202,966 with the flag, 0 without, 18,202,966 on the
//! commit before). Only the benchmark executables are linked this way,
//! never the library, the tests or anything a user runs; and
//! `ci/bench-compare.sh` fails a benchmark that measures 0, should another
//! cause appear.

#![forbid(unsafe_code)]

use std::io::{self, Write};

fn main() -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "cargo::rerun-if-changed=build.rs")?;
    // The target's OS, not the host's: a GNU-style linker on every Linux
    // target; other systems' linkers do not know the flag.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        writeln!(out, "cargo::rustc-link-arg-benches=-Wl,-z,norelro")?;
    }
    Ok(())
}
