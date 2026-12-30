use protocol::client::reader::{Delivery, Item, Unconfirmed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Waiting,
    Taken,
    Dropped,
    /// The agent may have it. Only the person sends it again.
    Unconfirmed {
        withdrawn: bool,
    },
}

impl From<&Item> for PromptState {
    fn from(item: &Item) -> Self {
        if let Some(Unconfirmed { withdrawn }) = item.unconfirmed {
            return Self::Unconfirmed { withdrawn };
        }
        match item.delivery {
            Delivery::Waiting => Self::Waiting,
            Delivery::Dropped(_) => Self::Dropped,
            Delivery::Taken(_) | Delivery::Unreported => Self::Taken,
        }
    }
}
