//! How a role in someone's AWS account trusts a hub's project. The policies people have made hold these, so none can
//! change.

use super::{AwsRole, ProjectId};

/// Who the hub's tokens are for, which an identity provider in AWS has to list.
pub const AUDIENCE: &str = "sts.amazonaws.com";

/// The identity provider a hub is to AWS, whose URL is this after `https://`. `hostname` is the hub's public address.
pub fn provider(hostname: &str) -> String {
    format!("oidc.{hostname}")
}

/// Who a token says it's from.
pub fn subject(project: &ProjectId) -> String {
    format!("project:{project}")
}

/// In a policy where its reader has to put their account's ID.
pub const ACCOUNT_ID: &str = "ACCOUNT_ID";

/// The trust policy of a role for `project`. The provider is in the role's account, and that's left to fill in when
/// there's no `role` yet.
pub fn policy(hostname: &str, project: &ProjectId, role: Option<&AwsRole>) -> String {
    let (partition, account) = role.and_then(partition_and_account).unwrap_or(("aws", ACCOUNT_ID));
    let (provider, subject) = (provider(hostname), subject(project));
    format!(
        r#"{{
  "Version": "2012-10-17",
  "Statement": [{{
    "Effect": "Allow",
    "Principal": {{
      "Federated": "arn:{partition}:iam::{account}:oidc-provider/{provider}"
    }},
    "Action": ["sts:AssumeRoleWithWebIdentity", "sts:TagSession"],
    "Condition": {{
      "StringEquals": {{
        "{provider}:aud": "{AUDIENCE}",
        "{provider}:sub": "{subject}"
      }}
    }}
  }}]
}}
"#
    )
}

/// The ID of the AWS account `role` is in.
pub fn account(role: &AwsRole) -> Option<&str> {
    partition_and_account(role).map(|(_, account)| account)
}

fn partition_and_account(role: &AwsRole) -> Option<(&str, &str)> {
    let mut parts = role.arn.split(':');
    let (Some("arn"), Some(partition), Some("iam"), Some(""), Some(account)) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let is_one = !account.is_empty() && account.bytes().all(|b| b.is_ascii_digit());
    let named = partition.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    (is_one && named).then_some((partition, account))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_policy_names_the_hub_and_project_and_the_account_once_theres_a_role() {
        let of = |arn: Option<&str>| {
            let role = arn.map(|arn| AwsRole { arn: arn.into(), region: "us-west-2".to_owned().try_into().unwrap() });
            let policy = policy("ada.hubs.example", &"p1".into(), role.as_ref());
            serde_json::from_str::<Value>(&policy).unwrap()["Statement"][0].clone()
        };
        let provider = |statement: &Value| statement["Principal"]["Federated"].clone();

        assert_eq!(
            of(None),
            json!({
                "Effect": "Allow",
                "Principal": { "Federated": "arn:aws:iam::ACCOUNT_ID:oidc-provider/oidc.ada.hubs.example" },
                "Action": ["sts:AssumeRoleWithWebIdentity", "sts:TagSession"],
                "Condition": { "StringEquals": {
                    "oidc.ada.hubs.example:aud": "sts.amazonaws.com",
                    "oidc.ada.hubs.example:sub": "project:p1",
                } },
            })
        );
        let elsewhere = of(Some("arn:aws-us-gov:iam::123456789012:role/ops/Deploy"));
        assert_eq!(provider(&elsewhere), "arn:aws-us-gov:iam::123456789012:oidc-provider/oidc.ada.hubs.example");
        let odd = of(Some(r#"arn:aws:iam::1"2:role/Deploy"#));
        assert_eq!(provider(&odd), "arn:aws:iam::ACCOUNT_ID:oidc-provider/oidc.ada.hubs.example");
    }
}
