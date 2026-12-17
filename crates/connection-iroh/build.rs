fn main() {
    println!("cargo:rerun-if-changed=src/nearby/bonjour.c");
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios")) {
        cc::Build::new().file("src/nearby/bonjour.c").compile("nearby");
    }
}
