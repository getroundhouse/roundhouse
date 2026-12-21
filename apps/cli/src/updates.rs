use std::fmt::Write as _;

use anyhow::Context as _;
use client_core::Connection;
use protocol::client::updates::{Check, UpdateAttempt, UpdateOutcome, UpdateStatus};

pub(crate) fn status(client: &Connection) -> client_core::Result<String> {
    Ok(updates_line(&client.update_status()?))
}

pub(crate) fn update(client: &Connection) -> anyhow::Result<String> {
    match client.check_and_update_hub().context("couldn't confirm whether the hub started updating")? {
        UpdateOutcome::Updating { to } => Ok(format!("the hub is updating to {to}")),
        UpdateOutcome::Current => Ok("no newer release it can update to".to_owned()),
        UpdateOutcome::Unavailable { reason } => anyhow::bail!("{reason}"),
    }
}

fn updates_line(update: &UpdateStatus) -> String {
    if matches!(update.check, Check::NotManaged | Check::NotChecked) {
        return "it hasn't read the update feed yet".to_owned();
    }
    if let Some(UpdateAttempt::UnderWay { to }) = &update.attempt {
        return format!("it's updating to {to}");
    }
    let mut line = match update.check.offered() {
        Some(version) => format!("it would update to {version}"),
        None => "no newer release it can update to".to_owned(),
    };
    if let Check::Failed { reason: problem, .. } = &update.check {
        let _ = write!(line, ", though its last read of the update feed failed: {problem}");
    }
    if let Some(UpdateAttempt::Failed { to, why }) = &update.attempt {
        let _ = write!(line, ". Its update to {to} failed: {why}");
    }
    line
}

#[cfg(test)]
mod tests {
    use protocol::client::updates::Reading;
    use test_hub::{HubBuild, TestHub};

    use super::*;

    #[test]
    fn a_service_s_status_says_what_it_found_in_the_update_feed() {
        let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
        let client = hub.connector_with_seven()(&"cli".into()).unwrap();
        let offer = |version: Option<&str>, attempt| {
            let reading = Reading { at_ms: 1, version: version.map(str::to_owned) };
            hub.set_hub_update(Check::Checked(reading), attempt);
            status(&client).unwrap()
        };

        assert_eq!(status(&client).unwrap(), "it hasn't read the update feed yet");
        assert_eq!(offer(None, None), "no newer release it can update to");
        assert!(update(&client).is_err(), "the test hub's feed is unreachable");
        assert_eq!(hub.asked().count("HubUpdates.check_and_update"), 1);
        assert_eq!(offer(Some("0.1.9"), None), "it would update to 0.1.9");
        let previous = Some(Reading { at_ms: 1, version: Some("0.1.9".into()) });
        hub.set_hub_update(Check::Failed { at_ms: 2, reason: "offline".into(), previous }, None);
        assert_eq!(
            status(&client).unwrap(),
            "it would update to 0.1.9, though its last read of the update feed failed: offline"
        );
        let started = Some(UpdateAttempt::UnderWay { to: "0.1.9".into() });
        assert_eq!(offer(Some("0.1.10"), started), "it's updating to 0.1.9");
        assert_eq!(update(&client).unwrap(), "the hub is updating to 0.1.9");
        assert_eq!(hub.asked().count("hub_update_to"), 0);
        let failed = Some(UpdateAttempt::Failed { to: "0.1.9".into(), why: "offline".into() });
        assert_eq!(offer(Some("0.1.10"), failed), "it would update to 0.1.10. Its update to 0.1.9 failed: offline");
        assert_eq!(hub.asked().count("subscribe"), 0);
        hub.wire().respond_seven("HubUpdates.check_and_update", UpdateOutcome::Current);
        assert_eq!(update(&client).unwrap(), "no newer release it can update to");
    }
}
