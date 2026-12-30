use protocol::capability::output::TodoList;
use protocol::capability::setup::ToolServerState;
use protocol::model::limits::Limit;
use protocol::model::{
    AccountId, ChangeSummary, ContextUsage, ConversationCache, LineCounts, ModelListKey, Observation, ObservationKey,
    Observed, OwnPullRequestDetail, OwnPullRequestSaid, ReferenceAsk, ReferenceSaid, RepositoryUnseen, Rev,
    WorkspaceId,
};

use super::keepers::Unkept;
use super::kept::Table;
pub(crate) use super::kind::{Form, Kind};
pub(crate) use super::subjects::{ChatKey, GoesWith, WaitKey};
use super::tables::Tables;
use crate::hub::accounts::say_the_same;

pub(crate) struct WorkspaceLines;

impl Kind for WorkspaceLines {
    type Of = WorkspaceId;
    type Value = LineCounts;

    const FORM: Form = Form { table: "workspace_lines", version: 1 };
    // As of when its worker stopped watching, which would have said of any change until then, rather than as of the
    // last summary that differed, which can show an hour-old time for lines right a moment ago.
    const UNKEPT: Unkept = Unkept::AsOfThen;

    fn observation(workspace_id: &WorkspaceId, lines: Observed<LineCounts>, rev: Rev) -> Option<Observation> {
        Some(Observation::WorkspaceLines { workspace_id: workspace_id.clone(), lines, rev })
    }

    fn key(workspace_id: &WorkspaceId) -> Option<ObservationKey> {
        Some(ObservationKey::WorkspaceLines { workspace_id: workspace_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.workspace_lines
    }

    fn goes_with(workspace_id: &WorkspaceId) -> Option<GoesWith<'_>> {
        Some(GoesWith::Worktree(workspace_id))
    }
}

pub(crate) struct WorkspaceChanges;

impl Kind for WorkspaceChanges {
    type Of = WorkspaceId;
    type Value = ChangeSummary;

    const FORM: Form = Form { table: "workspace_changes", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfThen;

    fn observation(workspace_id: &WorkspaceId, changes: Observed<ChangeSummary>, rev: Rev) -> Option<Observation> {
        Some(Observation::WorkspaceChanges { workspace_id: workspace_id.clone(), changes, rev })
    }

    fn key(workspace_id: &WorkspaceId) -> Option<ObservationKey> {
        Some(ObservationKey::WorkspaceChanges { workspace_id: workspace_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.workspace_changes
    }

    fn goes_with(workspace_id: &WorkspaceId) -> Option<GoesWith<'_>> {
        Some(GoesWith::Worktree(workspace_id))
    }
}

pub(crate) struct Referenced;

impl Kind for Referenced {
    type Of = ReferenceAsk;
    type Value = ReferenceSaid;

    const FORM: Form = Form { table: "referenced", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(reference: &ReferenceAsk, said: Observed<ReferenceSaid>, rev: Rev) -> Option<Observation> {
        Some(Observation::Reference { reference: reference.clone(), said, rev })
    }

    fn key(reference: &ReferenceAsk) -> Option<ObservationKey> {
        Some(ObservationKey::Reference { reference: reference.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.referenced
    }
}

pub(crate) struct WorkspacePullRequest;

impl Kind for WorkspacePullRequest {
    type Of = WorkspaceId;
    type Value = OwnPullRequestSaid;

    const FORM: Form = Form { table: "workspace_pull_request", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(
        workspace_id: &WorkspaceId,
        pull_request: Observed<OwnPullRequestSaid>,
        rev: Rev,
    ) -> Option<Observation> {
        Some(Observation::WorkspacePullRequest { workspace_id: workspace_id.clone(), pull_request, rev })
    }

    fn key(workspace_id: &WorkspaceId) -> Option<ObservationKey> {
        Some(ObservationKey::WorkspacePullRequest { workspace_id: workspace_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.workspace_pull_request
    }
}

pub(crate) struct WorkspacePullRequestDetail;

impl Kind for WorkspacePullRequestDetail {
    type Of = WorkspaceId;
    type Value = OwnPullRequestDetail;

    const FORM: Form = Form { table: "workspace_pull_request_detail", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(
        workspace_id: &WorkspaceId,
        detail: Observed<OwnPullRequestDetail>,
        rev: Rev,
    ) -> Option<Observation> {
        Some(Observation::WorkspacePullRequestDetail { workspace_id: workspace_id.clone(), detail, rev })
    }

    fn key(workspace_id: &WorkspaceId) -> Option<ObservationKey> {
        Some(ObservationKey::WorkspacePullRequestDetail { workspace_id: workspace_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.workspace_pull_request_detail
    }
}

pub(crate) struct WorkspaceRepositoryUnseen;

impl Kind for WorkspaceRepositoryUnseen {
    type Of = WorkspaceId;
    type Value = Option<RepositoryUnseen>;

    const FORM: Form = Form { table: "workspace_repository_unseen", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(
        workspace_id: &WorkspaceId,
        unseen: Observed<Option<RepositoryUnseen>>,
        rev: Rev,
    ) -> Option<Observation> {
        Some(Observation::WorkspaceRepositoryUnseen { workspace_id: workspace_id.clone(), unseen, rev })
    }

    fn key(workspace_id: &WorkspaceId) -> Option<ObservationKey> {
        Some(ObservationKey::WorkspaceRepositoryUnseen { workspace_id: workspace_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.workspace_repository_unseen
    }
}

pub(crate) struct ModelCatalog;

impl Kind for ModelCatalog {
    type Of = ModelListKey;
    type Value = protocol::capability::settings::ModelCatalog;

    // Bumped when `ModelListKey::Preflight` dropped `project` and `repository` (checkout-free preflight).
    const FORM: Form = Form { table: "model_catalog", version: 4 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(list: &ModelListKey, catalog: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::ModelCatalog { list: list.clone(), catalog, rev })
    }

    fn key(list: &ModelListKey) -> Option<ObservationKey> {
        Some(ObservationKey::ModelCatalog { list: list.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.model_catalog
    }
}

pub(crate) struct AccountIdentity;

impl Kind for AccountIdentity {
    type Of = AccountId;
    type Value = protocol::model::AccountIdentity;

    const FORM: Form = Form { table: "account_identity", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(account: &AccountId, identity: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::AccountIdentity { account: account.clone(), identity, rev })
    }

    fn key(account: &AccountId) -> Option<ObservationKey> {
        Some(ObservationKey::AccountIdentity { account: account.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.account_identity
    }
}

/// An agent says only some at a time, so each hearing is merged with what's kept.
pub(crate) struct AccountLimits;

impl Kind for AccountLimits {
    type Of = AccountId;
    type Value = Vec<Limit>;

    const FORM: Form = Form { table: "account_limits", version: 3 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    /// Only the list of every account's limits says them, which follows the table's changes.
    fn observation(_: &AccountId, _: Observed<Self::Value>, _: Rev) -> Option<Observation> {
        None
    }

    fn key(_: &AccountId) -> Option<ObservationKey> {
        None
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.account_limits
    }

    fn says_the_same(held: &Self::Value, read: &Self::Value) -> bool {
        say_the_same(held, read)
    }
}

pub(crate) struct ChatContext;

impl Kind for ChatContext {
    type Of = ChatKey;
    type Value = ContextUsage;

    const FORM: Form = Form { table: "session_context", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(of: &ChatKey, context: Observed<ContextUsage>, rev: Rev) -> Option<Observation> {
        Some(Observation::ChatContext { chat_id: of.chat_id.clone(), context, rev })
    }

    fn key(of: &ChatKey) -> Option<ObservationKey> {
        Some(ObservationKey::ChatContext { chat_id: of.chat_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.chat_context
    }
}

pub(crate) struct ChatGoal;

impl Kind for ChatGoal {
    type Of = ChatKey;
    type Value = Option<protocol::capability::turns::Goal>;

    const FORM: Form = Form { table: "session_goal", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(
        of: &ChatKey,
        goal: Observed<Option<protocol::capability::turns::Goal>>,
        rev: Rev,
    ) -> Option<Observation> {
        Some(Observation::ChatGoal { chat_id: of.chat_id.clone(), goal, rev })
    }

    fn key(of: &ChatKey) -> Option<ObservationKey> {
        Some(ObservationKey::ChatGoal { chat_id: of.chat_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.chat_goal
    }
}

pub(crate) struct ChatTodos;

impl Kind for ChatTodos {
    type Of = ChatKey;
    type Value = TodoList;

    const FORM: Form = Form { table: "session_todos", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(of: &ChatKey, todos: Observed<TodoList>, rev: Rev) -> Option<Observation> {
        Some(Observation::ChatTodos { chat_id: of.chat_id.clone(), todos, rev })
    }

    fn key(of: &ChatKey) -> Option<ObservationKey> {
        Some(ObservationKey::ChatTodos { chat_id: of.chat_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.chat_todos
    }
}

/// Gone as its run ends and as another starts.
pub(crate) struct ChatToolServers;

impl Kind for ChatToolServers {
    type Of = ChatKey;
    type Value = Vec<ToolServerState>;

    const FORM: Form = Form { table: "session_tool_servers", version: 1 };
    const UNKEPT: Unkept = Unkept::Gone;

    fn observation(of: &ChatKey, servers: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::ChatToolServers { chat_id: of.chat_id.clone(), servers, rev })
    }

    fn key(of: &ChatKey) -> Option<ObservationKey> {
        Some(ObservationKey::ChatToolServers { chat_id: of.chat_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.chat_tool_servers
    }
}

pub(crate) struct ChatCache;

impl Kind for ChatCache {
    type Of = ChatKey;
    type Value = ConversationCache;

    const FORM: Form = Form { table: "session_cache", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(of: &ChatKey, cache: Observed<ConversationCache>, rev: Rev) -> Option<Observation> {
        Some(Observation::ChatCache { chat_id: of.chat_id.clone(), cache, rev })
    }

    fn key(of: &ChatKey) -> Option<ObservationKey> {
        Some(ObservationKey::ChatCache { chat_id: of.chat_id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.chat_cache
    }
}

pub(crate) struct WaitRead;

impl Kind for WaitRead {
    type Of = WaitKey;
    type Value = protocol::model::WaitRead;

    const FORM: Form = Form { table: "wait_read", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(of: &WaitKey, read: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::WaitRead { chat_id: of.chat_id.clone(), wait: of.wait.clone(), read, rev })
    }

    fn key(of: &WaitKey) -> Option<ObservationKey> {
        Some(ObservationKey::WaitRead { chat_id: of.chat_id.clone(), wait: of.wait.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.wait_read
    }
}
