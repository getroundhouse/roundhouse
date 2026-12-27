use rrpc_jobs::Job;

use super::{
    AbsolutePath, Answer, ClientCommand, ClientTarget, CommandContext, CommandSpec, GrantId, Offer, Permissions,
    Refusal, Submission,
};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{ApprovalId, SessionId};

struct Offers;
impl rrpc::Domain for Offers {
    type Key = ();

    const NAME: &'static str = "computer.offers";
}

#[rrpc::service]
pub trait ComputerAccess {
    /// Replaces this connection's offer. `None` withdraws it. A client with no offer can still answer requests.
    #[rpc(timeout = RPC_TIMEOUT, ordering = Offers(()))]
    fn advertise(offer: Option<Offer>) -> Command<Result<(), Refusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn decide(chat: SessionId, id: ApprovalId, answer: Answer) -> Command<Result<(), Refusal>>;

    /// Also succeeds when the permission has already gone.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn revoke(grant: GrantId) -> Command<Result<(), Refusal>>;

    #[subscription]
    fn permissions() -> State<Permissions, Permissions>;
}

#[rrpc::service]
pub trait CommandExecutor {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn resolve_folder(target: ClientTarget, cwd: Option<String>) -> Query<Result<AbsolutePath, Refusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn start(
        ctx: CommandContext,
        job: Job<ClientCommand>,
        spec: CommandSpec,
    ) -> Command<Result<Submission<ClientCommand>, Refusal>>;
}
