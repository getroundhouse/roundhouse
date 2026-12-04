//! `docs/reference/claude-cli.md` has what the CLI does with a login its hub holds.

use protocol::model::AgentLogin;
use tokio::process::Command;

const TOKEN_ENV: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// What the CLI would use before the token. A machine that sets one would otherwise run the agent under it, whatever
/// login its hub chose.
pub(super) const OUTRANKS_THE_TOKEN: &[&str] = &[
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_CUSTOM_HEADERS",
];

/// Requests sent elsewhere would carry the token with them.
const SENDS_IT_ELSEWHERE: &str = "ANTHROPIC_BASE_URL";

/// With no login, the CLI uses whatever this machine's environment gives it, as GitHub's tokens pass to an agent unless
/// its hub holds a GitHub login. The stream startup then checks the login with `login_check`, since the CLI's settings
/// can put credentials back after the process starts.
pub(in crate::claude) fn run_under(command: &mut Command, login: Option<&AgentLogin>) {
    let Some(login) = login else { return };
    for name in OUTRANKS_THE_TOKEN.iter().chain([&SENDS_IT_ELSEWHERE]) {
        command.env_remove(name);
    }
    command.env(TOKEN_ENV, login.token.as_str());
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use protocol::model::LoginToken;

    use super::*;

    fn given<'a>(command: &'a Command, name: &str) -> Option<&'a OsStr> {
        command.as_std().get_envs().find(|(set, _)| *set == OsStr::new(name)).and_then(|(_, value)| value)
    }

    fn taken_out(command: &Command, name: &str) -> bool {
        command.as_std().get_envs().any(|(set, value)| set == OsStr::new(name) && value.is_none())
    }

    #[test]
    fn a_login_sets_the_token_and_takes_out_what_would_outrank_it() {
        let mut command = Command::new("claude");
        command.env("ANTHROPIC_API_KEY", "the-machines-api-key");

        run_under(&mut command, Some(&AgentLogin { token: LoginToken::new("a-made-up-token") }));

        assert_eq!(given(&command, TOKEN_ENV), Some(OsStr::new("a-made-up-token")));
        for name in OUTRANKS_THE_TOKEN.iter().chain([&SENDS_IT_ELSEWHERE]) {
            assert!(taken_out(&command, name), "{name}");
        }
    }

    #[test]
    fn without_a_login_the_machines_variables_are_left_alone() {
        let mut command = Command::new("claude");
        let machines = [
            ("ANTHROPIC_API_KEY", "the-machines-api-key"),
            ("ANTHROPIC_BASE_URL", "https://elsewhere.example"),
            (TOKEN_ENV, "the-machines-token"),
        ];
        command.envs(machines);

        run_under(&mut command, None);

        for (name, value) in machines {
            assert_eq!(given(&command, name), Some(OsStr::new(value)), "{name}");
        }
    }
}
