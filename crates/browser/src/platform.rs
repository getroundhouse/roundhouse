use std::path::PathBuf;

/// A platform Chrome for Testing publishes a build for, by the name its listing gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacArm64,
    MacX64,
    Linux64,
    LinuxArm64,
    Win64,
    Win32,
}

impl Platform {
    /// `None` on a platform Chrome for Testing has no build for.
    pub fn of_this_machine() -> Option<Self> {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        match (os, arch) {
            ("macos", "aarch64") => Some(Self::MacArm64),
            ("macos", "x86_64") => Some(Self::MacX64),
            ("linux", "x86_64") => Some(Self::Linux64),
            ("linux", "aarch64") => Some(Self::LinuxArm64),
            ("windows", "x86_64") => Some(Self::Win64),
            ("windows", "x86") => Some(Self::Win32),
            _ => None,
        }
    }

    pub fn listed_as(self) -> &'static str {
        match self {
            Self::MacArm64 => "mac-arm64",
            Self::MacX64 => "mac-x64",
            Self::Linux64 => "linux64",
            Self::LinuxArm64 => "linux-arm64",
            Self::Win64 => "win64",
            Self::Win32 => "win32",
        }
    }

    /// The browser's program, from where its archive is unpacked. Every archive holds one folder,
    /// `chrome-<platform>`.
    pub fn program(self) -> PathBuf {
        let folder = PathBuf::from(format!("chrome-{}", self.listed_as()));
        match self {
            Self::MacArm64 | Self::MacX64 => {
                folder.join("Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing")
            }
            Self::Linux64 | Self::LinuxArm64 => folder.join("chrome"),
            Self::Win64 | Self::Win32 => folder.join("chrome.exe"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_has_a_build_on_every_platform_the_hub_runs_on() {
        let platform = Platform::of_this_machine().unwrap();

        let expected = if cfg!(target_os = "macos") {
            "mac-"
        } else if cfg!(target_os = "windows") {
            "win"
        } else {
            "linux"
        };
        assert!(platform.listed_as().starts_with(expected), "{platform:?}");
    }
}
