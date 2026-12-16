use std::time::Duration;

use rrpc::{message, protocol, service};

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
    Accepted(#[n(1)] Title),
    #[n(2)]
    Empty,
}

// A short interactive call can share the read budget.
const INTERACTIVE: Duration = Duration::from_secs(5);

#[service]
pub trait Catalog {
    #[rpc(timeout = INTERACTIVE, retry = deduplicated)]
    fn rename(request: Title) -> Command<Rename>;

    #[rpc(timeout = INTERACTIVE, retry = safe)]
    fn current() -> Query<Title>;

    #[subscription]
    fn titles() -> State<Vec<Title>, Title>;
}

#[protocol(profile = crate::PrintShop, subscription_open_timeout = Duration::from_secs(3), subscription_read_timeout = INTERACTIVE)]
pub trait Storefront: Catalog + Labels {}

#[service]
pub trait Labels {
    #[rpc(timeout = INTERACTIVE, retry = deduplicated)]
    fn rename(request: Title) -> Command<Rename>;
}

impl rrpc::Apply<Title> for Vec<Title> {
    fn apply(&mut self, title: Title, _: u64) -> rrpc::Result<()> {
        self.clear();
        self.push(title);
        Ok(())
    }
}
