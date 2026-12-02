//! An install or a package stamps a build with `ROUNDHOUSE_BUILD` and `ROUNDHOUSE_BUILD_NUMBER`, and any other build
//! says `-dev`. The stamp comes from whatever makes the install or the package, not a build script, which would rebuild
//! the crates above it on every commit.
//!
//! Each binary reads the stamp with [`this_build!`], and `main` passes the [`Build`] down. A library that read it would
//! change with every stamp, and every crate above it with it, so no build could reuse what the one before it compiled.
//! *Unconfirmed.*

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StampedBuild {
    version: &'static str,
    number: u64,
}

impl StampedBuild {
    /// Refuses a version that can't name a directory on its own: one that's empty, `.` or `..`, or has a `/`.
    pub const fn new(version: &'static str, number: u64) -> Option<Self> {
        if is_plain_name(version) { Some(Self { version, number }) } else { None }
    }

    pub const fn version(&self) -> &'static str {
        self.version
    }

    pub const fn number(&self) -> u64 {
        self.number
    }

    /// Tells it from every other build, even two of one commit with different changes.
    pub fn dir_name(&self) -> String {
        format!("{}-{}", self.version, self.number)
    }

    pub fn is_dir_name(name: &str) -> bool {
        Self::number_in_dir_name(name).is_some()
    }

    /// The number of the build a directory named as [`Self::dir_name`] names is of, which puts it in order among
    /// builds without the build itself.
    pub fn number_in_dir_name(name: &str) -> Option<u64> {
        let (version, number) = name.rsplit_once('-')?;
        let parsed = number.parse::<u64>().ok()?;
        (!version.is_empty() && parsed.to_string() == number).then_some(parsed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    stamped: Option<StampedBuild>,
}

impl Build {
    pub const UNSTAMPED: Self = Self { stamped: None };

    /// One stamped with only one of the two, or with a version [`StampedBuild::new`] refuses, doesn't compile, since
    /// [`this_build!`] evaluates it as a constant.
    #[doc(hidden)]
    pub const fn from_stamp(version: Option<&'static str>, number: Option<&'static str>) -> Self {
        Self { stamped: stamped(version, number) }
    }

    pub const fn stamped(self) -> Option<StampedBuild> {
        self.stamped
    }

    pub const fn version(self) -> &'static str {
        match self.stamped {
            Some(build) => build.version,
            None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
        }
    }

    /// Puts builds in order, which a commit hash can't. A build with no number is never replaced.
    pub const fn number(self) -> Option<u64> {
        match self.stamped {
            Some(build) => Some(build.number),
            None => None,
        }
    }
}

impl From<StampedBuild> for Build {
    fn from(stamped: StampedBuild) -> Self {
        Self { stamped: Some(stamped) }
    }
}

/// A macro, so the stamp is read where it's expanded, which is a binary, rather than here.
#[macro_export]
macro_rules! this_build {
    () => {
        const { $crate::Build::from_stamp(option_env!("ROUNDHOUSE_BUILD"), option_env!("ROUNDHOUSE_BUILD_NUMBER")) }
    };
}

const fn stamped(version: Option<&'static str>, number: Option<&'static str>) -> Option<StampedBuild> {
    match (version, number) {
        (Some(version), Some(number)) => {
            let Ok(number) = u64::from_str_radix(number, 10) else {
                panic!("ROUNDHOUSE_BUILD_NUMBER has to be a number");
            };
            match StampedBuild::new(version, number) {
                Some(build) => Some(build),
                None => panic!("ROUNDHOUSE_BUILD has to be one plain name, without a /, since it names a directory"),
            }
        }
        (None, None) => None,
        (Some(_), None) | (None, Some(_)) => {
            panic!("ROUNDHOUSE_BUILD and ROUNDHOUSE_BUILD_NUMBER are set together or not at all")
        }
    }
}

const fn is_plain_name(name: &str) -> bool {
    let mut rest = name.as_bytes();
    if matches!(rest, [] | [b'.'] | [b'.', b'.']) {
        return false;
    }
    while let [first, others @ ..] = rest {
        if *first == b'/' {
            return false;
        }
        rest = others;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_has_to_name_one_directory() {
        for version in ["abc123def456", "abc123def456-dirty-20261108120000", "0.1.0-dev", "..a", "a.."] {
            assert!(StampedBuild::new(version, 1).is_some(), "{version}");
        }
        for version in ["", ".", "..", "a/b", "/abc", "abc/", "../abc"] {
            assert_eq!(StampedBuild::new(version, 1), None, "{version}");
        }
    }

    /// A version can have a `-` of its own, so the number is what follows the last.
    #[test]
    fn a_build_s_directory_says_its_number() {
        for (version, number) in [("0.1.371", 1_794_519_400), ("abc123-dirty-20261108120000", 7), ("0.1.9", 0)] {
            let name = StampedBuild::new(version, number).unwrap().dir_name();
            assert_eq!(StampedBuild::number_in_dir_name(&name), Some(number), "{name}");
        }
        for other in ["current", ".update", "0.1.9", "0.1.9-", "-7", "0.1.9-07"] {
            assert_eq!(StampedBuild::number_in_dir_name(other), None, "{other}");
        }
    }

    #[test]
    fn a_stamp_names_the_build_and_its_number_and_no_stamp_says_dev() {
        let stamped = Build::from_stamp(Some("abc123"), Some("7"));
        assert_eq!((stamped.version(), stamped.number()), ("abc123", Some(7)));
        assert_eq!(stamped.stamped(), StampedBuild::new("abc123", 7));

        let unstamped = Build::from_stamp(None, None);
        assert_eq!(unstamped, Build::UNSTAMPED);
        assert_eq!((unstamped.version(), unstamped.number()), (concat!(env!("CARGO_PKG_VERSION"), "-dev"), None));
    }
}
