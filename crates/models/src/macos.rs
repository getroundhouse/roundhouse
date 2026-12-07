use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};

/// Whether this Mac's macOS is `major` or later, as a model, or what runs it, can need.
pub fn macos_is_at_least(major: u8) -> bool {
    let oldest = NSOperatingSystemVersion { majorVersion: major.into(), minorVersion: 0, patchVersion: 0 };
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(oldest)
}

#[cfg(test)]
mod tests {
    use super::macos_is_at_least;

    #[test]
    fn this_mac_has_a_macos_the_app_runs_on_and_none_has_the_last_there_could_be() {
        assert!(macos_is_at_least(11));
        assert!(!macos_is_at_least(u8::MAX));
    }
}
