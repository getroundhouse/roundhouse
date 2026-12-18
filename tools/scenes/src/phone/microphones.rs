#[cfg(target_os = "macos")]
pub fn microphones(headset: Option<&str>, cx: &mut gpui_kit::App) {
    let mut inputs = vec![sound::MicrophoneChoice { id: "built-in".into(), name: "iPhone Microphone".into() }];
    if let Some(id) = headset {
        inputs.push(sound::MicrophoneChoice { id: id.into(), name: "AirPods Pro".into() });
    }
    mobile::show_microphones(sound::Microphones { default_name: None, inputs }, cx);
}
