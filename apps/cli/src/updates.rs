use std::fmt::Write as _;

use client_core::Connection;
use protocol::client::admin::HubUpdateTo;
use protocol::client::updates::{Check, UpdateStatus};
use protocol::model::UpdateAttempt;

pub(crate) fn status(client: &Connection) -> client_core::Result<String> {
    Ok(updates_line(&client.update_status()?))
}

pub(crate) fn update(client: &Connection) -> client_core::Result<String> {
    let status = client.update_status()?;
    let Some(version) = status.check.offered() else {
        return Ok(updates_line(&status));
    };
    client.call(HubUpdateTo { version: version.to_owned() })?;
    Ok(format!("the hub is updating to {version}, and restarts on it once it's placed, with its agents still at work"))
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
    use protocol::fixtures::observed;
    use protocol::model::{HubUpdate, Rev};
    use test_hub::{HubBuild, TestHub};

    use super::*;

    #[test]
    fn a_service_s_status_says_what_it_found_in_the_update_feed() {
        let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
        let client = hub.connector_with_seven()(&"cli".into()).unwrap();
        hub.wire().omit_update_records();
        let offer = |version, problem: Option<&str>, attempt| {
            if problem.is_none() {
                hub.observe(observed::release_offered(version));
            }
            hub.set_hub_update(HubUpdate {
                looked_at_ms: 1,
                problem: problem.map(str::to_owned),
                attempt,
                rev: Rev::default(),
            });
            status(&client).unwrap()
        };

        assert_eq!(status(&client).unwrap(), "it hasn't read the update feed yet");
        assert_eq!(offer(None, None, None), "no newer release it can update to");
        assert_eq!(update(&client).unwrap(), "no newer release it can update to");
        assert_eq!(offer(Some("0.1.9"), None, None), "it would update to 0.1.9");
        assert_eq!(
            offer(None, Some("offline"), None),
            "it would update to 0.1.9, though its last read of the update feed failed: offline"
        );
        assert_eq!(hub.asked().count("hub_update_to"), 0);
        assert!(update(&client).unwrap_err().is_conflict());
        assert_eq!(hub.asked().count("hub_update_to"), 1);
        assert_eq!(hub.asked().last("hub_update_to").unwrap()["version"], "0.1.9");
        let started = Some(UpdateAttempt::UnderWay { to: "0.1.9".into() });
        assert_eq!(offer(Some("0.1.10"), None, started), "it's updating to 0.1.9");
        // Only the hub can say whether the first update is still under way at admission.
        assert!(update(&client).unwrap_err().is_conflict());
        assert_eq!(hub.asked().count("hub_update_to"), 2);
        assert_eq!(hub.asked().last("hub_update_to").unwrap()["version"], "0.1.10");
        let failed = Some(UpdateAttempt::Failed { to: "0.1.9".into(), why: "offline".into() });
        assert_eq!(
            offer(Some("0.1.10"), None, failed),
            "it would update to 0.1.10. Its update to 0.1.9 failed: offline"
        );
        assert_eq!(hub.asked().count("subscribe"), 0);
    }
}
