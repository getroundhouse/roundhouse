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
    let hubs = vault.load().ok();
    let diagnostics =
        mobile::start_telemetry(&data_dir, std::env::var(protocol::paths::ENV_LOG).ok().as_deref(), hubs.as_ref());
    let preferences = Preferences::in_dir(&data_dir, |_| {
        tracing::warn!(name: "app.preferences_failed", "Couldn't keep the app's preferences");
    });
    let settings = Settings::in_dir(&data_dir, |_| {
        tracing::warn!(name: "app.settings_failed", "Couldn't keep the app's settings");
    });
    let network = Arc::new(mobile::this_phones());
    let (links, opened) = flume::unbounded();
    let runtime = match client_dial::ClientRuntime::new("roundhouse-ios") {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(name: "app.runtime_failed", %error, "Couldn't start the client runtime");
            return;
        }
    };
    let runtime_handle = runtime.handle().clone();
    let application =
        gpui_kit::Application::with_platform(gpui_platform_ios::current_platform(false)).with_assets(Assets);
    application.on_open_urls(move |urls| {
        for url in urls {
            let _ = links.send(url);
        }
    });
    application.run(move |cx| {
        gpui_kit::init(cx);
        cx.set_global(diagnostics);
        gpui_platform_ios::ios::set_status_bar_style(gpui_platform_ios::StatusBarContentStyle::Light);
        let options = gpui_kit::WindowOptions::default();
        let startup = mobile::Startup {
            runtime: runtime_handle,
            vault,
            hubs: hubs.unwrap_or_default(),
            preferences,
            links: opened,
        };
        let opening = mobile::open_window(startup, settings, options, cx);
        cx.spawn(async move |_| {
            if opening.await.is_err() {
                tracing::error!(name: "app.window_failed", "Couldn't open the window");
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
