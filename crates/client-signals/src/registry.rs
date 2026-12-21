use std::sync::LazyLock;

use telemetry_sdk::client::definitions::Definitions;

// Watch only the declarations. Watching source directories rebuilds the hub on unrelated edits.
macro_rules! declarations {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../", $path)))),*]
    };
}

const DECLARATIONS: &[(&str, &str)] = declarations![
    "apps/mobile-ios/src/telemetry.json",
    "crates/client-ui/src/telemetry.json",
    "crates/dictation/src/dictation/telemetry.json",
    "crates/dictation/src/model/telemetry.json",
    "crates/dictation-ui/src/telemetry.json",
    "crates/model-asr-nemotron/src/telemetry.json",
    "crates/sound/src/microphone/telemetry.json",
    "crates/telemetry-sdk/src/telemetry.json",
];

/// Only embed declarations. A hub can describe a feature that doesn't run on its platform.
pub static SIGNALS: LazyLock<Definitions> = LazyLock::new(|| {
    let mut signals = Definitions::default();
    for &(path, source) in DECLARATIONS {
        let feature: Definitions = serde_json::from_str(source)
            .unwrap_or_else(|error| panic!("Invalid telemetry declaration in {path}: {error}"));
        signals.events.extend(feature.events);
        signals.spans.extend(feature.spans);
        signals.metrics.extend(feature.metrics);
    }
    signals
});
