//! The native messaging host as a program of its own.
//!
//! A browser starts a host by its manifest's `path` with **no arguments** —
//! Native Messaging has no way to pass a flag. So this binary exists solely
//! to be that path; it does GUI work, just stdin/stdout. The main program
//! still answers `--nmhost` for manual testing.

#[path = "helper.rs"]
mod helper;

fn main() {
    helper::serve();
}
