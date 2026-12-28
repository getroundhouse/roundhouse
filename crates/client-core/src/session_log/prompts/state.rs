use protocol::client::reader::Delivery;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Waiting,
    Taken,
    Dropped,
}

impl From<Delivery> for PromptState {
    fn from(delivery: Delivery) -> Self {
        match delivery {
            Delivery::Waiting => Self::Waiting,
            Delivery::Dropped(_) => Self::Dropped,
            Delivery::Taken(_) | Delivery::Unreported => Self::Taken,
        }
    }
}
