/// Whether dictation's model runs on this platform: on a Mac, an iPhone and an iPad, and not yet on Windows or Linux, so
/// the app offers nothing there that dictates. Where it does, [`crate::Model::runs_here`] says whether it runs on this
/// device, such as one with a macOS too old for it.
pub const DICTATES: bool = cfg!(any(target_os = "macos", target_os = "ios"));
