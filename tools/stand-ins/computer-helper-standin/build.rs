fn main() {
    // The Swift runtime's path, which the helper's crate needs on a Mac for Cua Driver, as
    // `crates/computer-helper/build.rs` says.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}
