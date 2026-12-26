// A release build opens no console window on Windows, which would otherwise give every program one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use desktop::checkout::{Checkout, built_from, take_note};

release_guard::forbid_testing_in_release!(feature = "testing");

const BUILD: protocol::Build = protocol::this_build!();
const BUILT_FROM: Option<&str> = built_from(BUILD, env!("CARGO_MANIFEST_DIR"));

fn main() {
    if !cfg!(target_os = "macos") {
        // SAFETY: main hasn't started any other threads that could read the environment.
        unsafe { std::env::set_var(dictation::ONNX_TELEMETRY_OPT_OUT, "1") };
    }
    desktop::appimage::leave_behind();
    let installed = desktop::updates::run_hooks();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let note = take_note(&mut args);
    if args == [desktop::updates::HUB_ONLY] {
        if let Err(error) = desktop::start_hub_only(BUILD) {
            tracing::error!(name: "update.hub_failed", %error, "Could not start the updated hub");
            std::process::exit(1);
        }
        return;
    }
    desktop::run(BUILD, Checkout::of_this_build(BUILT_FROM, note), installed);
}
