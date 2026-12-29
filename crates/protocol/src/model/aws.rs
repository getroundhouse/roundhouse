use rrpc::minicbor::{Decoder, decode};
use serde::{Deserialize, Serialize};

/// The IAM role a project's workspaces use, and the region their tools use when they name none.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AwsRole {
    /// Such as `arn:aws:iam::123456789012:role/Deploy`. Only AWS can say whether there's such a role.
    #[n(1)]
    pub arn: String,
    #[n(2)]
    pub region: AwsRegion,
}

impl AwsRole {
    /// Whether it's written as a role's ARN is, rather than, say, a user's.
    pub fn is_written_as_one(&self) -> bool {
        let parts: Vec<_> = self.arn.splitn(6, ':').collect();
        let ["arn", partition, "iam", "", account, role] = parts[..] else { return false };
        partition.starts_with("aws")
            && account.len() == 12
            && account.bytes().all(|b| b.is_ascii_digit())
            && role
                .strip_prefix("role/")
                .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_graphic()))
    }
}

/// Such as `us-west-2`. It's part of a hostname and a line of AWS's config, so it has only the characters of a region.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
pub struct AwsRegion(#[cbor(decode_with = "validated")] String);

fn validated<C>(decoder: &mut Decoder<'_>, _: &mut C) -> Result<String, decode::Error> {
    AwsRegion::try_from(decoder.str()?.to_owned()).map(String::from).map_err(decode::Error::message)
}

#[derive(thiserror::Error, Debug, PartialEq, Eq)]
#[error("That isn’t an AWS region. One looks like us-west-2.")]
pub struct NotARegion;

impl AwsRegion {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AwsRegion {
    type Error = NotARegion;

    fn try_from(text: String) -> Result<Self, NotARegion> {
        let is_one = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if text.is_empty() || !text.bytes().all(is_one) {
            return Err(NotARegion);
        }
        Ok(Self(text))
    }
}

impl From<AwsRegion> for String {
    fn from(region: AwsRegion) -> String {
        region.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_roles_arn_is_taken_for_one() {
        let written =
            |arn: &str| AwsRole { arn: arn.into(), ..crate::fixtures::aws_role("Deploy") }.is_written_as_one();
        for role in ["arn:aws:iam::111122223333:role/Deploy", "arn:aws-us-gov:iam::111122223333:role/ci/Deploy"] {
            assert!(written(role), "{role}");
        }
        for wrong in [
            "Deploy",
            "arn:aws:iam::111122223333:user/ada",
            "arn:aws:iam::ACCOUNT_ID:role/Deploy",
            "arn:aws:iam::111122223333:role/",
            "arn:aws:iam::111122223333:role/Deploy, which security approved",
            "arn:aws:sts::111122223333:assumed-role/Deploy/ada",
        ] {
            assert!(!written(wrong), "{wrong}");
        }
    }

    #[test]
    fn a_region_cant_change_the_hostname_or_the_config_its_put_in() {
        let region = |text: &str| AwsRegion::try_from(text.to_owned()).map(String::from);
        assert_eq!(region("us-gov-west-1"), Ok("us-gov-west-1".to_owned()));
        for wrong in ["", "us-west-2.example.com/", "US-WEST-2", "us-west-2\ncredential_process = x"] {
            assert_eq!(region(wrong), Err(NotARegion), "{wrong}");
            assert!(rrpc::decode::<AwsRegion>(&rrpc::encode(wrong.to_owned()).unwrap()).is_err(), "{wrong}");
        }
    }
}
