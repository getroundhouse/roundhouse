release_guard::forbid_testing_in_release!(feature = "testing");

#[cfg(target_os = "ios")]
fn main() {
    use std::path::PathBuf;
    use std::sync::Arc;

    use client_core::this_device::Preferences;
    use mobile::{Assets, DeviceVault, Settings};

    // The app's container. iOS gives every app one, and backs this directory up.
    let data_dir = std::env::var_os("HOME").map_or_default(PathBuf::from).join("Library/Application Support");
    let vault = Arc::new(DeviceVault::new(&data_dir));
    let preferences = Preferences::in_dir(&data_dir, |e| eprintln!("couldn't keep the app's preferences: {e}"));
    let settings = Settings::in_dir(&data_dir, |e| eprintln!("couldn't keep the app's settings: {e}"));
    let network = Arc::new(mobile::this_phones());
    let (links, opened) = flume::unbounded();
    let application =
        gpui_kit::Application::with_platform(gpui_platform_ios::current_platform(false)).with_assets(Assets);
    application.on_open_urls(move |urls| {
        for url in urls {
            let _ = links.send(url);
        }
    });
    application.run(move |cx| {
        gpui_kit::init(cx);
        gpui_platform_ios::ios::set_status_bar_style(gpui_platform_ios::StatusBarContentStyle::Light);
        let options = gpui_kit::WindowOptions::default();
        let opening = mobile::open_window(vault, preferences, settings, opened, options, cx);
        cx.spawn(async move |_| {
            if let Err(e) = opening.await {
                eprintln!("couldn't open the window: {e:#}");
            }
        })
        .detach();
        mobile::start_dictation(&data_dir, network, cx);
    });
}

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("roundhouse-ios runs on an iPhone. apps/mobile-ios/README.md says how to build it.");
    std::process::exit(1);
}
