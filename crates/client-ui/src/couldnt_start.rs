use protocol::client::startup::StartupFailure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CouldntStart {
    pub heading: String,
    pub says: String,
}

/// Why a hub couldn't start, for a person who has Try again beside it. `computer` is what the hub runs on, such as
/// "This Mac", and `hub` the name of one that's elsewhere.
pub fn couldnt_start(computer: &str, hub: Option<&str>, why: &StartupFailure) -> CouldntStart {
    let named = hub.unwrap_or("the hub");
    let (heading, says) = match why {
        StartupFailure::DiskFull => (
            format!("Couldn’t update {named}"),
            format!("{computer} is out of disk space. Free some up, then try again. Nothing was lost."),
        ),
        StartupFailure::TooOld { release } => {
            let there = hub.map_or(String::new(), |hub| format!(" on {hub}"));
            (
                format!("Update to Roundhouse {release} first"),
                format!(
                    "This version can’t update a hub from before {release}. Install {release}{there} and open it once, \
                     then update. Nothing was lost."
                ),
            )
        }
        StartupFailure::TooNew => (
            format!("Couldn’t open {named}"),
            format!(
                "A newer version of Roundhouse has already updated it. Update Roundhouse on {}.",
                lowered(computer)
            ),
        ),
        StartupFailure::Other(why) => (format!("Couldn’t start {named}"), why.clone()),
        StartupFailure::Unknown => (format!("Couldn’t start {named}"), "It didn’t say why.".to_owned()),
    };
    CouldntStart { heading, says }
}

/// As it's written inside a sentence.
fn lowered(computer: &str) -> String {
    computer.strip_prefix("This ").map_or_else(|| computer.to_owned(), |kind| format!("this {kind}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hub_here_and_one_elsewhere_each_say_where_to_put_it_right() {
        let old = StartupFailure::TooOld { release: "1.0".to_owned() };
        let says = |computer, hub, why: &StartupFailure| {
            let CouldntStart { heading, says } = couldnt_start(computer, hub, why);
            format!("{heading}. {says}")
        };

        assert_eq!(
            says("This Mac", None, &StartupFailure::DiskFull),
            "Couldn’t update the hub. This Mac is out of disk space. Free some up, then try again. Nothing was lost."
        );
        assert_eq!(
            says("Studio", Some("Studio"), &StartupFailure::DiskFull),
            "Couldn’t update Studio. Studio is out of disk space. Free some up, then try again. Nothing was lost."
        );
        assert_eq!(
            says("Studio", Some("Studio"), &old),
            "Update to Roundhouse 1.0 first. This version can’t update a hub from before 1.0. Install 1.0 on Studio \
             and open it once, then update. Nothing was lost."
        );
        assert_eq!(
            says("This Mac", None, &StartupFailure::TooNew),
            "Couldn’t open the hub. A newer version of Roundhouse has already updated it. Update Roundhouse on this Mac."
        );
    }
}
