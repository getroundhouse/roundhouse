use protocol::model::RepoId;

/// None of these can start while another is under way, so a button or key pressed twice does it once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Busy {
    Free,
    Creating(RepoId),
    /// Its record says which, from the moment the hub has the request.
    Moving,
}

impl Busy {
    pub fn is_free(&self) -> bool {
        *self == Busy::Free
    }

    pub fn creating_in(&self) -> Option<&RepoId> {
        match self {
            Busy::Creating(repo) => Some(repo),
            Busy::Free | Busy::Moving => None,
        }
    }
}
