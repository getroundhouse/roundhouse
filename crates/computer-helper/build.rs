fn main() {
    // On a Mac, Cua Driver captures the screen with `screencapturekit`, which is partly Swift and links the Swift
    // runtime by `@rpath`. Its build script adds `/usr/lib/swift`, where macOS keeps that runtime, only to the programs
    // in that crate's package, so each package with a program that links this crate adds it too, as this one does for
    // its tests.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}
