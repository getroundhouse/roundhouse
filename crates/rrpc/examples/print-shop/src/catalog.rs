use std::time::Duration;

use rrpc::{AtRevision, message, protocol, service};

#[message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    #[n(1)]
    pub name: String,
}

#[message]
#[derive(Debug, PartialEq, Eq)]
pub enum Rename {
    #[n(1)]
    Accepted(#[n(1)] AtRevision<Title>),
    #[n(2)]
    Empty,
}

// A short interactive call can share the read budget.
const INTERACTIVE: Duration = Duration::from_secs(5);

#[service]
pub trait Catalog {
    #[rpc(timeout = INTERACTIVE)]
    fn rename(request: Title) -> Command<Rename>;

    #[rpc(timeout = INTERACTIVE)]
    fn current() -> Query<Option<Title>>;

    #[subscription]
    fn title() -> State<Option<Title>, Title>;
}

#[protocol(profile = crate::PrintShop, subscription_open_timeout = Duration::from_secs(3), subscription_read_timeout = INTERACTIVE)]
pub trait Storefront: Catalog + Labels {}

#[service]
pub trait Labels {
    #[rpc(timeout = INTERACTIVE)]
    fn rename(request: Title) -> Command<()>;

    #[rpc(timeout = INTERACTIVE)]
    fn current() -> Query<Option<Title>>;
}

impl rrpc::Apply<Title> for Option<Title> {
    fn apply(&mut self, title: Title, _: u64) -> rrpc::Result<()> {
        *self = Some(title);
        Ok(())
    }
}
