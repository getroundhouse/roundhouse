/// A Mac, an iPhone and an iPad can. Windows and Linux can't yet, so the app offers nothing there that hears it.
pub const HEARS: bool = cfg!(any(target_os = "macos", target_os = "ios"));
