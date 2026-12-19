use super::sessions::SessionRename;
use super::workspaces::WorkspaceRename;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::Title;

#[rrpc::service]
pub trait Chats {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: SessionRename) -> Command<RenameOutcome>;
}

#[rrpc::service]
pub trait Workspaces {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: WorkspaceRename) -> Command<RenameOutcome>;
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameOutcome {
    #[n(1)]
    Renamed(#[n(1)] rrpc::AtRevision<AcceptedTitle>),
    #[n(2)]
    Missing,
    #[n(3)]
    EmptyTitle,
    #[n(4)]
    TitleTooLong {
        #[n(1)]
        maximum: u32,
    },
}

// Only a newly accepted title has the manual input limit. Records can carry older, longer titles.
#[rrpc::message(transparent)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedTitle(
    #[n(1)]
    #[cbor(with = "accepted")]
    pub Title,
);

mod accepted {
    use rrpc::minicbor::decode::Error as DecodeError;
    use rrpc::minicbor::encode::{Error as EncodeError, Write};
    use rrpc::minicbor::{Decoder, Encoder};

    use super::Title;

    pub(super) fn encode<C, W: Write>(
        title: &Title,
        out: &mut Encoder<W>,
        _: &mut C,
    ) -> Result<(), EncodeError<W::Error>> {
        out.str(title.as_str())?;
        Ok(())
    }

    pub(super) fn decode<C>(decoder: &mut Decoder<'_>, _: &mut C) -> Result<Title, DecodeError> {
        let text = decoder.str()?;
        let title = Title::typed(text).map_err(DecodeError::message)?;
        if title.as_str() != text {
            return Err(DecodeError::message("untidy title"));
        }
        Ok(title)
    }
}

#[cfg(test)]
mod tests {
    use super::{AcceptedTitle, RenameOutcome};
    use crate::client::v7::ClientToHub;
    use crate::model::Title;

    #[test]
    fn manual_titles_use_separate_commands_on_seven() {
        for name in ["Chats.rename", "Workspaces.rename"] {
            let method = ClientToHub::spec().method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Command);
            assert_eq!(method.timeout, Some(std::time::Duration::from_secs(3)));
            assert!(!method.ordered);
        }
    }

    #[test]
    fn the_accepted_title_is_already_tidy_and_bounded() {
        for invalid in [String::new(), "two\nlines".into(), "x".repeat(Title::MOST_TYPED_CHARS + 1)] {
            let reply =
                RenameOutcome::Renamed(rrpc::AtRevision { value: AcceptedTitle(Title::stored(invalid)), revision: 1 });
            let bytes = rrpc::encode(reply).unwrap();
            assert_eq!(rrpc::decode::<RenameOutcome>(&bytes), Err(rrpc::Error::Malformed));
        }
    }
}
