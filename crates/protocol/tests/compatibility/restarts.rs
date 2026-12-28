use protocol::capability::Report;
use protocol::client::HubStatus;
use protocol::fixtures::limits::models_week;
use protocol::frame;

#[test]
fn a_worker_that_says_every_limit_its_account_has_says_so_and_keeps_its_form() {
    let line = br#"{"report":"account_limits","limits":[{"id":"seven_days/Fable","label":"Fable","group":"Weekly by model","amount":{"kind":"share","used_percent":88},"window_minutes":10080,"resets_at_ms":9,"covers":{"of":"other"},"at_zero":"stops","heard_at_ms":null,"standing":"other"}],"complete":true}"#;
    let report: Report = frame::decode(line).unwrap();

    let Report::AccountLimits { limits, complete, gone } = &report else { panic!("{report:?}") };
    assert!(complete);
    assert_eq!(limits, &[models_week("Fable", 88, 9)]);
    assert!(gone.is_empty(), "a worker that names none");
    assert_eq!(frame::encode(&report).unwrap(), [&line[..], b"\n"].concat());
}

#[test]
fn a_worker_that_says_a_limit_has_gone_names_it_and_keeps_its_form() {
    let line = br#"{"report":"account_limits","limits":[],"gone":["credits"]}"#;
    let report: Report = frame::decode(line).unwrap();

    let Report::AccountLimits { gone, complete, .. } = &report else { panic!("{report:?}") };
    assert_eq!((gone.as_slice(), *complete), (&["credits".into()][..], false));
    assert_eq!(frame::encode(&report).unwrap(), [&line[..], b"\n"].concat());
}

#[test]
fn the_worker_retention_fields_keep_their_form() {
    let fields = r#""pid":7,"hub_version":"a","protocol_version":4,"started_at_ms":1,"workers":4,"running_sessions":2,"clients":1,"on_demand":true"#;
    let now: HubStatus =
        serde_json::from_str(&format!(r#"{{{fields},"keeps_workers":true,"oldest_protocol_version":3}}"#)).unwrap();
    assert_eq!((now.keeps_workers, now.oldest_protocol_version), (true, Some(3)));
    let before: HubStatus = serde_json::from_str(&format!("{{{fields}}}")).unwrap();
    assert_eq!((before.keeps_workers, before.oldest_protocol_version), (false, None), "from a hub from before");
}
