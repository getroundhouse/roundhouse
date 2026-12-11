#[cfg(any(test, feature = "testing"))]
use std::path::Path;
use std::path::PathBuf;

/// Where the hub's browser gets its builds of Chrome: Google's listing for this machine, which only a test's hub reads
/// another of.
#[derive(Clone, Debug)]
pub struct BrowserBuilds {
    /// `None` where Chrome for Testing has no build for this machine.
    pub(crate) source: Option<browser::Source>,
}

impl BrowserBuilds {
    pub fn googles() -> Self {
        Self { source: browser::Source::googles() }
    }

    /// The Chrome a hub runs from these builds, kept in `dir`, the hub's browser folder. `None` where Chrome for
    /// Testing has no build for this machine, so a hub there runs no browser.
    pub fn kept_in(self, dir: PathBuf) -> Option<HubChrome> {
        self.source.map(|source| HubChrome { dir, source })
    }
}

/// The Chrome a hub runs: the folder that holds its builds, its profile and its log, and where its builds come from.
#[derive(Clone, Debug)]
pub struct HubChrome {
    pub(crate) dir: PathBuf,
    pub(crate) source: browser::Source,
}

/// Whether a hub can run a browser, which its settings say, and without which they have no switch for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubBrowser {
    CanRun,
    CantRun,
}

#[cfg(test)]
impl HubChrome {
    /// The browser of a test's hub whose data is in `dir`, which looks for builds where nothing listens, so it asks
    /// nobody for one.
    pub(crate) fn of_a_test_in(dir: &Path) -> Option<Self> {
        BrowserBuilds::from_env(|_| None).kept_in(dir.join("browser"))
    }
}

#[cfg(test)]
impl HubBrowser {
    /// Whether a test's hub whose data is in `dir` can run a browser, as [`HubChrome::of_a_test_in`] has it.
    pub(crate) fn of_a_test_in(dir: &Path) -> Self {
        Self::of(HubChrome::of_a_test_in(dir).as_ref())
    }
}

impl HubBrowser {
    pub fn of(chrome: Option<&HubChrome>) -> Self {
        if chrome.is_some() { Self::CanRun } else { Self::CantRun }
    }
}

#[cfg(any(test, feature = "testing"))]
impl BrowserBuilds {
    /// The version of the build a test puts in place of Chrome, which the stand-in says it is.
    const STAND_IN: &str = "158.0.8127.107";

    /// The listing at the address the variable [`protocol::testing::ENV_TEST_BROWSER_LISTING`] names, and otherwise
    /// one nobody serves, so a test's hub never reads Google's.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        let listing = var(protocol::testing::ENV_TEST_BROWSER_LISTING)
            .unwrap_or_else(|| format!("{}/listing.json", fetching::serving::NOWHERE));
        let platform = browser::Platform::of_this_machine();
        Self { source: platform.map(|platform| browser::Source { listing, platform }) }
    }

    /// Where a test puts its stand-in for Chrome, as a hub's one build, given the hub's browser folder, `browser/` of
    /// its data directory. `None` where Chrome for Testing has no build for this machine.
    pub fn stand_in_at(browser_dir: &Path) -> Option<PathBuf> {
        let platform = browser::Platform::of_this_machine()?;
        Some(browser_dir.join("builds").join(Self::STAND_IN).join(platform.program()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tests_hub_reads_the_listing_the_test_names_and_otherwise_one_nobody_serves() {
        let served = "http://127.0.0.1:9/listing.json";
        let named = |name: &str| (name == protocol::testing::ENV_TEST_BROWSER_LISTING).then(|| served.to_string());

        let listings = [BrowserBuilds::from_env(named), BrowserBuilds::from_env(|_| None)]
            .map(|builds| builds.source.map(|source| source.listing));

        let here = browser::Platform::of_this_machine().is_some();
        let nowhere = format!("{}/listing.json", fetching::serving::NOWHERE);
        assert_eq!(listings, [here.then(|| served.to_string()), here.then_some(nowhere)]);
    }
}
