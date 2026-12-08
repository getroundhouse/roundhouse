use std::env;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    windows_resources::embed(&windows_resources::COMMAND_LINE, None, |name| env::var(name).ok())?;
    Ok(())
}
