use crate::model::AwsRole;

#[expect(clippy::unwrap_used, reason = "us-west-2 is a region")]
pub fn aws_role(name: &str) -> AwsRole {
    AwsRole {
        arn: format!("arn:aws:iam::123456789012:role/{name}"),
        region: "us-west-2".to_owned().try_into().unwrap(),
    }
}
