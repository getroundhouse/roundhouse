//! How many migrations there were before some of them, counting the floor's, so a test can make an older database.

pub(crate) const BEFORE_LOCAL_PROJECT_GITHUB: usize = 146;

pub(crate) const BEFORE_WORKSPACE_SCRIPTS: usize = 143;

pub(crate) const AT_THE_FLOOR: usize = super::migration::STARTS_AT.migrations;

pub(crate) const BEFORE_WORKSPACE_PLACEMENT: usize = 80;

pub(crate) const BEFORE_GITHUB_SET_UP: usize = 85;

pub(crate) const BEFORE_GITHUB_ACCOUNT_REMOVAL: usize = 86;

pub(crate) const BEFORE_PULL_REQUEST_LINKS: usize = 90;

pub(crate) const BEFORE_WAITS_AS_FACETS: usize = 92;

pub(crate) const BEFORE_ACCOUNT_IDENTITY_OBSERVED: usize = 93;

pub(crate) const BEFORE_ACCOUNT_LIMITS_OBSERVED: usize = 94;

pub(crate) const BEFORE_SESSION_CONTEXT_OBSERVED: usize = 95;

pub(crate) const BEFORE_SESSION_CACHE_OBSERVED: usize = 96;

pub(crate) const BEFORE_WAIT_READ_OBSERVED: usize = 97;

pub(crate) const BEFORE_GITHUB_USERS_OBSERVED: usize = 98;

pub(crate) const BEFORE_REACH_OBSERVED: usize = 99;

pub(crate) const BEFORE_APPS_OBSERVED: usize = 100;

pub(crate) const BEFORE_BRANCHES_OBSERVED: usize = 101;

pub(crate) const BEFORE_WORKER_BUILD_OBSERVED: usize = 102;

pub(crate) const BEFORE_TITLES_TIDIED: usize = 105;

pub(crate) const BEFORE_TASK_KINDS_GIVEN: usize = 107;

pub(crate) const BEFORE_REPO_LINKS: usize = 110;

pub(crate) const BEFORE_BROWSER_ON: usize = 114;

pub(crate) const BEFORE_PROJECT_TOOL_SERVERS: usize = 115;

pub(crate) const BEFORE_FOLLOWS: usize = 116;

pub(crate) const BEFORE_TOLD_THROUGH_THE_QUEUE: usize = 117;

pub(crate) const BEFORE_COMPUTER_ON: usize = 119;

pub(crate) const BEFORE_STARTED_BY: usize = 121;

pub(crate) const BEFORE_FOLLOW_KINDS: usize = 122;

pub(crate) const BEFORE_REPOSITORIES: usize = 123;

pub(crate) const BEFORE_INDEPENDENT_IDS: usize = 126;

pub(crate) const BEFORE_AUTO_UPDATE: usize = 132;

pub(crate) const BEFORE_REMOVING_GLOBAL_SERVERS: usize = 139;

pub(crate) const BEFORE_CODEX_APPS_ON: usize = 145;

pub(crate) const BEFORE_CHAT_EXECUTION: usize = 147;

pub(crate) const BEFORE_LOCAL_STORAGE: usize = 152;

pub(crate) const BEFORE_TRANSCRIPT: usize = 154;

pub(crate) const BEFORE_RECORDED_COMMANDS: usize = 160;

pub(crate) const BEFORE_EARLIER_FACTS: usize = 161;

pub(crate) const BEFORE_CALL_GROUPS: usize = 164;

pub(crate) const BEFORE_SETTLED_PROMPTS: usize = 165;
