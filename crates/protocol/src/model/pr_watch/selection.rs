use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SelectionError {
    #[error("a pull request number must be between 1 and 2147483647")]
    Number,
    #[error("give at least one pull request number")]
    Empty,
    #[error("a pull request number was given more than once")]
    Duplicate,
}

#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64")]
pub struct PullRequestNumber(#[cbor(decode_with = "number")] u64);

fn number<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<u64, rrpc::minicbor::decode::Error> {
    PullRequestNumber::try_from(decoder.u64()?)
        .map(PullRequestNumber::get)
        .map_err(rrpc::minicbor::decode::Error::message)
}

impl PullRequestNumber {
    pub fn get(self) -> u64 {
        self.0
    }

    /// As in "#6, #7".
    pub fn named(numbers: &[PullRequestNumber]) -> String {
        numbers.iter().map(|number| format!("#{}", number.0)).collect::<Vec<_>>().join(", ")
    }
}

impl TryFrom<u64> for PullRequestNumber {
    type Error = SelectionError;

    /// A pull request's number is one of the numbers GitHub counts issues and pull requests by together.
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        let number = super::super::IssueNumber::try_from(value).map_err(|_| SelectionError::Number)?;
        Ok(Self(number.get()))
    }
}

#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(try_from = "Vec<PullRequestNumber>")]
pub struct PullRequestSelection(#[cbor(decode_with = "validated")] Vec<PullRequestNumber>);

fn validated<C>(
    decoder: &mut rrpc::minicbor::Decoder<'_>,
    _: &mut C,
) -> Result<Vec<PullRequestNumber>, rrpc::minicbor::decode::Error> {
    PullRequestSelection::try_from(decoder.decode::<Vec<_>>()?)
        .map(|value| value.0)
        .map_err(rrpc::minicbor::decode::Error::message)
}

impl PullRequestSelection {
    pub fn numbers(&self) -> &[PullRequestNumber] {
        &self.0
    }
}

impl From<PullRequestNumber> for PullRequestSelection {
    fn from(number: PullRequestNumber) -> Self {
        Self(vec![number])
    }
}

impl TryFrom<Vec<PullRequestNumber>> for PullRequestSelection {
    type Error = SelectionError;

    fn try_from(mut numbers: Vec<PullRequestNumber>) -> Result<Self, Self::Error> {
        if numbers.is_empty() {
            return Err(SelectionError::Empty);
        }
        numbers.sort_unstable();
        if numbers.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(SelectionError::Duplicate);
        }
        Ok(Self(numbers))
    }
}

#[cfg(test)]
mod tests {
    use super::PullRequestNumber;

    #[test]
    fn a_wire_number_must_be_a_valid_pull_request() {
        assert_eq!(rrpc::decode::<PullRequestNumber>(&[0]), Err(rrpc::Error::Malformed));
    }
}
