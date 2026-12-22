/// What last came of reading something from the hub. It stays while the same thing is read again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Data<T> {
    /// The first read is still going.
    #[default]
    Waiting,
    Ready(T),
    Failed(rrpc::Error),
}

impl<T> Data<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            Self::Waiting | Self::Failed(_) => None,
        }
    }
}

impl<T> From<rrpc::Result<T>> for Data<T> {
    fn from(answer: rrpc::Result<T>) -> Self {
        answer.map_or_else(Self::Failed, Self::Ready)
    }
}
