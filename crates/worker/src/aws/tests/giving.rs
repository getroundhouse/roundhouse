use std::time::Duration;

use hyper::StatusCode;
use protocol::fixtures::aws_role;
use serde_json::json;

use super::support::{Ran, Stage, key};

#[tokio::test]
async fn tools_share_the_roles_credentials_until_the_role_changes() {
    let mut stage = Stage::with("Deploy").await;

    let (ran, ()) = tokio::join!(stage.runs(), stage.signs_in(aws_role("Deploy"), "FIRST"));

    let printed = json!({
        "Version": 1,
        "AccessKeyId": "FIRST",
        "SecretAccessKey": "made+up/secret",
        "SessionToken": "made+up/session==",
        "Expiration": "2026-12-28T23:00:23Z",
    });
    assert_eq!(ran, Ran { worked: true, printed: printed.to_string(), said: String::new() });
    let [asked] = &stage.sts.heard()[..] else { panic!("more than one exchange") };
    assert_eq!((asked.method.as_str(), asked.path.as_str()), ("POST", "/"));
    assert_eq!(
        asked.body,
        "Action=AssumeRoleWithWebIdentity&Version=2011-06-15\
         &RoleArn=arn%3Aaws%3Aiam%3A%3A123456789012%3Arole%2FDeploy&WebIdentityToken=made%2Eup"
    );
    // As each hub that connects sets it again.
    stage.aws.set(Some(aws_role("Deploy"))).await.unwrap();
    assert_eq!(stage.runs().await, ran);
    assert!(stage.hub.heard_nothing_more());

    stage.aws.set(Some(aws_role("Read"))).await.unwrap();
    let (ran, ()) = tokio::join!(stage.runs(), stage.signs_in(aws_role("Read"), "SECOND"));
    assert_eq!(ran.key(), "SECOND");

    // A process that began with the role still runs the command.
    stage.aws.set(None).await.unwrap();
    let (ran, ()) = tokio::join!(stage.runs(), stage.hub_refuses("This project has no AWS role."));
    assert_eq!(ran, Ran::failed("This project has no AWS role.\n"));
}

#[tokio::test]
async fn a_refusal_from_aws_says_what_its_trust_policy_needs_and_no_token() {
    let mut stage = Stage::with("Deploy").await;
    let refusal = "<ErrorResponse xmlns=\"https://sts.amazonaws.com/doc/2011-06-15/\"><Error><Type>Sender</Type>\
        <Code>AccessDenied</Code><Message>Not authorized to perform sts:AssumeRoleWithWebIdentity</Message></Error>\
        </ErrorResponse>";
    stage.aws_says(StatusCode::FORBIDDEN, refusal);

    let (ran, ()) = tokio::join!(stage.runs(), stage.hub_signs("made.up", aws_role("Deploy")));

    let said = "AWS refused arn:aws:iam::123456789012:role/Deploy (AccessDenied): Not authorized to perform \
                sts:AssumeRoleWithWebIdentity. The role has to exist, and its trust policy has to name this project and \
                allow both sts:AssumeRoleWithWebIdentity and sts:TagSession.\n";
    assert_eq!(ran, Ran::failed(said));
}

#[tokio::test]
async fn credentials_are_renewed_before_tools_would_refuse_them() {
    let mut stage = Stage::with("Deploy").await;
    let mut credentials = stage.aws.credentials();
    tokio::join!(credentials.current(), stage.signs_in(aws_role("Deploy"), "FIRST")).0.unwrap();

    credentials.kept.as_mut().unwrap().since -= Duration::from_mins(39);
    assert_eq!(key(credentials.current().await.unwrap().as_str()), "FIRST");
    assert!(stage.hub.heard_nothing_more());

    credentials.kept.as_mut().unwrap().since -= Duration::from_mins(2);
    let given = tokio::join!(credentials.current(), stage.signs_in(aws_role("Deploy"), "SECOND")).0;
    assert_eq!(key(given.unwrap().as_str()), "SECOND");
}
