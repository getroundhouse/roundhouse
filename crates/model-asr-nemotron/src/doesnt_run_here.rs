use std::fmt;

use crate::OLDEST_MACOS;

/// Why the model can't run on this device, which [`crate::runs_here`] says. Its words are for the person, after a
/// sentence such as "Dictation can't run on this Mac."
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DoesntRunHere {
    /// This Mac's macOS is older than [`OLDEST_MACOS`].
    OlderMacos,
    /// iOS lets the app use less memory than the model needs on this device.
    TooLittleMemory,
    /// ONNX Runtime's library isn't where the app ships it, beside its executable, as the reason given says.
    NoRuntime(String),
    /// ONNX Runtime's library is there, and wouldn't load, for the reason given. A process tries once.
    RuntimeDidntLoad(String),
}

/// What a runtime that won't load may need, beyond what ships with the app. ONNX Runtime's library for Windows imports
/// Microsoft's C++ runtime, which a Windows may not have.
const RUNTIME_NEEDS: &str =
    if cfg!(windows) { " ONNX Runtime needs Microsoft's Visual C++ Redistributable installed." } else { "" };

impl fmt::Display for DoesntRunHere {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OlderMacos => write!(f, "It needs macOS {OLDEST_MACOS} or later."),
            Self::TooLittleMemory => f.write_str("Its model needs more memory than iOS lets the app use here."),
            Self::NoRuntime(why) => write!(f, "{why}. Installing the app again puts it back."),
            Self::RuntimeDidntLoad(why) => write!(f, "{why}.{RUNTIME_NEEDS} The app tries again when it next opens."),
        }
    }
}
