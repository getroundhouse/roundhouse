use std::sync::Arc;

use process::Environment;
use protocol::client::ErrorCode;
use protocol::fixtures::aws_role;
use protocol::model::AwsRole;

use super::support::Stage;
use crate::git_environment::required_environment;
use crate::testing::given;

/// Whose own login is the profile `staging`.
fn machine() -> Arc<Environment> {
    let named = [
        ("AWS_ACCESS_KEY_ID", "the machine's"),
        ("AWS_PROFILE", "staging"),
        ("AWS_REGION", "eu-west-1"),
        ("AWS_BEARER_TOKEN_BEDROCK", "the machine's"),
        ("AWS_CREDENTIAL_FILE", "/the/machines"),
        ("AWS_PAGER", "less"),
    ];
    Arc::new(named.into_iter().fold(given(), |given, (name, value)| given.with(name, value)))
}

fn var(stage: &Stage, name: &str) -> Option<String> {
    stage.aws.over(machine()).var(name).map(|value| value.into_string().unwrap())
}

#[tokio::test]
async fn what_the_worker_starts_uses_the_role_in_place_of_the_machines_login() {
    let stage = Stage::new().await;
    let with = |name| var(&stage, name);
    assert_eq!(with("AWS_PROFILE").as_deref(), Some("staging"));
    assert_eq!(with("AWS_CONFIG_FILE"), None);

    stage.aws.set(Some(aws_role("Deploy"))).await.unwrap();

    for hidden in ["AWS_ACCESS_KEY_ID", "AWS_PROFILE", "AWS_REGION", "AWS_BEARER_TOKEN_BEDROCK", "AWS_CREDENTIAL_FILE"]
    {
        assert_eq!(with(hidden), None, "{hidden}");
    }
    assert_eq!(with("AWS_PAGER").as_deref(), Some("less"), "what isn't about who it is stays");
    let (config, credentials) = (with("AWS_CONFIG_FILE").unwrap(), with("AWS_SHARED_CREDENTIALS_FILE").unwrap());
    let files = stage.files();
    let expected = format!(
        "[default]\nregion = us-west-2\ncredential_process = /opt/roundhoused aws-credential -- {}\n",
        files.display()
    );
    assert!(std::fs::read_to_string(&config).unwrap().ends_with(&expected));
    assert_eq!(std::fs::read_to_string(credentials).unwrap(), "");
    let required = required_environment(&stage.aws.over(machine()));
    let needed =
        [("AWS_CONFIG_FILE", config.as_str()), ("AWS_SDK_LOAD_CONFIG", "1"), ("AWS_EC2_METADATA_DISABLED", "true")];
    for given in needed {
        assert!(required.contains(&(given.0.into(), given.1.into())), "an agent's CLI can't filter out {given:?}");
    }

    stage.aws.set(None).await.unwrap();
    assert_eq!(with("AWS_PROFILE").as_deref(), Some("staging"));
    stage.aws.remove();
    assert!(!files.exists());
}

#[tokio::test]
async fn a_role_that_cant_be_applied_never_leaves_the_machines_login() {
    let stage = Stage::new().await;
    std::fs::write(stage.files(), "in the way").unwrap();

    assert_eq!(stage.aws.set(Some(aws_role("Deploy"))).await.unwrap_err().code, ErrorCode::Internal);

    assert_eq!(var(&stage, "AWS_PROFILE"), None);
    assert_eq!(var(&stage, "AWS_CONFIG_FILE"), Some(stage.files().join("config").display().to_string()));
    assert_eq!(var(&stage, "AWS_EC2_METADATA_DISABLED").as_deref(), Some("true"));
}

#[tokio::test]
async fn a_changed_role_that_cant_be_written_gives_no_credentials_until_one_can() {
    let mut stage = Stage::with("Deploy").await;
    let credentials = stage.files().join("credentials");
    std::fs::remove_file(&credentials).unwrap();
    std::fs::create_dir(&credentials).unwrap();

    // The first role's config is still there, with its region.
    stage.aws.set(Some(aws_role("Read"))).await.unwrap_err();
    let ran = stage.runs().await;
    assert!(!ran.worked && ran.said.contains("isn’t answering"), "{ran:?}");

    std::fs::remove_dir(&credentials).unwrap();
    stage.aws.set(Some(aws_role("Read"))).await.unwrap();
    let (ran, ()) = tokio::join!(stage.runs(), stage.signs_in(aws_role("Read"), "SECOND"));
    assert_eq!(ran.key(), "SECOND");
}

/// As when the worker dials again while its last connection's set is still being applied.
#[tokio::test]
async fn sets_that_overlap_leave_the_files_of_the_one_set_last() {
    let stage = Stage::new().await;
    let set = |region: &str| {
        let role = AwsRole { region: region.to_owned().try_into().unwrap(), ..aws_role("Deploy") };
        stage.aws.set(Some(role))
    };

    for (first, last) in [("us-west-2", "eu-west-1"), ("ap-south-1", "us-east-2")].into_iter().cycle().take(20) {
        let (one, two) = tokio::join!(set(first), set(last));

        one.and(two).unwrap();
        let config = std::fs::read_to_string(stage.files().join("config")).unwrap();
        assert!(config.contains(&format!("region = {last}\n")), "{config}");
    }
}
