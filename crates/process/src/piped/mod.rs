//! Starting a program with two pipes besides its stdio, one it reads and one it writes, as a browser's debugging pipe
//! is. Each platform hands them over its own way: Unix as descriptors 3 and 4, and Windows as inherited handles whose
//! values the program is told.

mod program;
#[cfg(test)]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub use program::{PipeNumbers, Piped, Pipes, start_piped};
#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
use windows as sys;
