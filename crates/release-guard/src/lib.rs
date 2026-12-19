//! Refuses release builds of shipped binaries when `testing` features are enabled.

#![warn(clippy::wildcard_enum_match_arm)]

/// Whether `release-guard`'s `testing` feature is enabled, which workspace feature unification turns on through
/// `test-hub`.
#[doc(hidden)]
pub const TESTING_ENABLED: bool = cfg!(feature = "testing");

/// Refuses a release build of a shipped binary when `testing` is enabled, as workspace feature unification turns it on
/// unless `CARGO_RESOLVER_FEATURE_UNIFICATION=selected` is set.
///
/// Pass `feature = "testing"` in a crate that defines its own `testing` feature so a direct `--features testing`
/// release build is also refused.
#[macro_export]
macro_rules! forbid_testing_in_release {
    () => {
        #[cfg(any(debug_assertions, test))]
        const _: bool = $crate::TESTING_ENABLED;
        #[cfg(all(not(debug_assertions), not(test)))]
        const _: () = if $crate::TESTING_ENABLED {
            panic!(
                "release binaries must not enable `testing`; build with CARGO_RESOLVER_FEATURE_UNIFICATION=selected"
            );
        };
    };
    (feature = "testing") => {
        $crate::forbid_testing_in_release!();
        #[cfg(all(not(debug_assertions), not(test), feature = "testing"))]
        compile_error!(
            "release binaries must not enable `testing`; build with CARGO_RESOLVER_FEATURE_UNIFICATION=selected"
        );
    };
}
