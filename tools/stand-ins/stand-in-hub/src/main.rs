//! Stands in for a hub of another build, which a test can't otherwise get. Unless it `--speaks-this-protocol`, it
//! refuses every hello, as across a real protocol break, and can only be seen and stopped.

#[cfg(unix)]
mod unix;

#[cfg(unix)]
fn main() {
    unix::main();
}

#[cfg(not(unix))]
fn main() {
    panic!("the stand-in hub listens only where there are Unix sockets");
}
