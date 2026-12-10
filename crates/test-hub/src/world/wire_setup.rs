use std::sync::Arc;

use hub::{Hub, PairingStandIn};
use protocol::client::github_repositories::GithubRepositories;
use protocol::client::tool_server_saves::SaveWhen;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, workspaces};
use protocol::model::{GithubSignIn, OwnPullRequest};
use protocol::pairing::PairingCode;

use super::types::{PairingWorld, RepositoriesSaid, ToolServerSaveWorld, World};
use crate::wire::{WireAction, WireRules};

const PAIRING_CODE: &str = "9f3k7m2p4q8w1x6z";

pub(super) fn pairing_stand_in() -> PairingStandIn {
    PairingStandIn {
        hub_name: "Ada’s MacBook Pro".to_string(),
        hub_key: "ab".repeat(32),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
        code: Some(PairingCode::from(PAIRING_CODE)),
        refuse: None,
    }
}

/// Builds the [`WireRules`] for `world`, keeping request-level fault injection and canned responses cleanly outside
/// `hub`.
pub(super) fn build_wire_rules(hub: &Arc<Hub>, world: &World) -> WireRules {
    let rules = WireRules {
        asked: world.asked.clone(),
        held_list: world.held_list.clone(),
        held_replies: world.held_replies.clone(),
        hangs_up_reading: world.hangs_up_reading.clone(),
        following: world.following.clone(),
        older_hub_build: world.hub.is_some(),
        ..WireRules::default()
    };
    rules.post_subscribe_feed.lock().clone_from(&world.feed);
    rules.following.attach_hub(Arc::clone(hub));

    add_github_repo_rules(&rules, world);
    add_github_login_rules(&rules, world);
    add_tool_server_rules(&rules, world);
    add_pairing_rules(&rules, hub, world.pairing);
    add_submission_rules(&rules, world);
    rules
}

fn add_github_repo_rules(rules: &WireRules, world: &World) {
    let pull_requests = world.github_says.pull_requests.clone();
    rules.respond(
        |req| matches!(req, ClientRequest::WorkspacePullRequest(_)),
        move |req| {
            let ClientRequest::WorkspacePullRequest(workspaces::WorkspacePullRequest { id }) = req else {
                return Err(ApiError::new(ErrorCode::Internal, "expected WorkspacePullRequest"));
            };
            Ok(ClientResponse::PullRequest(workspaces::PullRequestReply {
                pull_request: pull_requests.get(id).cloned(),
            }))
        },
    );

    match &world.github_says.repositories {
        RepositoriesSaid::Listed(listed) => {
            let listed = listed.clone();
            rules.respond(
                |req| matches!(req, ClientRequest::GithubRepositoryList(_)),
                move |req| {
                    let ClientRequest::GithubRepositoryList(asked) = req else {
                        return Err(ApiError::new(ErrorCode::Internal, "expected GithubRepositoryList"));
                    };
                    let search = asked.search.trim().to_lowercase();
                    let repositories = listed
                        .iter()
                        .filter(|seen| seen.repository.as_str().to_lowercase().contains(&search))
                        .cloned()
                        .collect();
                    Ok(ClientResponse::GithubRepositories(GithubRepositories { repositories, after: None }))
                },
            );
        }
        RepositoriesSaid::Reading => rules.hold_forever(|req| matches!(req, ClientRequest::GithubRepositoryList(_))),
        RepositoriesSaid::Failed(why) => {
            rules.refuse(
                |req| matches!(req, ClientRequest::GithubRepositoryList(_)),
                ApiError::new(ErrorCode::Unavailable, *why),
            );
        }
    }

    if let Some(error) = world.github_says.adding_refused.clone() {
        rules.refuse(|req| matches!(req, ClientRequest::RepoAddLinked(_)), error);
    }
}

fn add_github_login_rules(rules: &WireRules, world: &World) {
    if let Some(login) = world.hub_gh_login.clone() {
        rules.respond(
            |req| matches!(req, ClientRequest::HubGhLogin),
            move |_| Ok(ClientResponse::GhLogin(login.clone())),
        );
    }
    if let Some(logins) = world.machine_logins.clone() {
        rules.respond(
            |req| matches!(req, ClientRequest::HubMachineLogins),
            move |_| Ok(ClientResponse::MachineLogins(logins.clone())),
        );
    }
    if let Some(error) = world.gh_connect_refused.clone() {
        rules.refuse(|req| matches!(req, ClientRequest::GithubAccountConnectGh), error);
    }
    if let Some(error) = world.app_look_refused.clone() {
        rules.refuse(|req| matches!(req, ClientRequest::GithubAppInstallationsConnect(_)), error);
    }
    if let Some(status) = world.sign_in_answer.clone() {
        rules.respond(
            |req| matches!(req, ClientRequest::GithubSignInStart(_)),
            move |req| {
                let ClientRequest::GithubSignInStart(start) = req else {
                    return Err(ApiError::new(ErrorCode::Internal, "expected GithubSignInStart"));
                };
                Ok(ClientResponse::GithubSignIn(GithubSignIn {
                    id: start.id.clone(),
                    status: status.clone(),
                    rev: crate::wire::SYNTHETIC_REV,
                }))
            },
        );
    }
}

fn add_tool_server_rules(rules: &WireRules, world: &World) {
    match world.tool_server_save.clone() {
        ToolServerSaveWorld::Asking => rules.hold_forever(|req| matches!(req, ClientRequest::ToolServerSave(_))),
        ToolServerSaveWorld::Answers(answer) => {
            rules.add_rule(move |req| {
                let ClientRequest::ToolServerSave(save) = req else { return None };
                if save.when != SaveWhen::Listed {
                    return Some(WireAction::Reply(Box::new(protocol::client::ReplyOutcome::Error(ApiError::new(
                        ErrorCode::Unsupported,
                        "only SaveWhen::Listed is scripted in this world",
                    )))));
                }
                let outcome = match answer.clone() {
                    Ok(saved) => protocol::client::ReplyOutcome::Response(ClientResponse::ToolServerSaved(saved)),
                    Err(error) => protocol::client::ReplyOutcome::Error(error),
                };
                Some(WireAction::Reply(Box::new(outcome)))
            });
        }
        ToolServerSaveWorld::Refused => {}
    }
    if let Some(answer) = world.tool_sign_in_answer.clone() {
        rules.respond(
            |req| matches!(req, ClientRequest::ToolSignInStart(_)),
            move |_| answer.clone().map(ClientResponse::ToolSignInBegun),
        );
    }
    if let Some(error) = world.tool_server_reload_refused.clone() {
        rules.refuse(|req| matches!(req, ClientRequest::SessionReloadToolServer(_)), error);
    }
}

fn add_pairing_rules(rules: &WireRules, hub: &Arc<Hub>, pairing: Option<PairingWorld>) {
    match pairing {
        Some(PairingWorld { paired_device: Some(name) }) => {
            let hub = Arc::clone(hub);
            *rules.on_pairing_wait.lock() = Some(Box::new(move || {
                tokio::spawn(async move {
                    let _ = hub.seed_pair_device(&PairingCode::from(PAIRING_CODE), name, "dev-1").await;
                });
            }));
        }
        Some(PairingWorld { paired_device: None }) => {}
        None => {
            rules.refuse(
                |req| matches!(req, ClientRequest::PairingStart | ClientRequest::PairingWait(_)),
                ApiError::new(ErrorCode::Unsupported, "pairing isn't configured in this test world"),
            );
        }
    }
}

fn add_submission_rules(rules: &WireRules, world: &World) {
    if !world.accept_submissions {
        rules.hold_forever(|req| {
            matches!(
                req,
                ClientRequest::WorkspaceCreate(_)
                    | ClientRequest::WorkspaceRegenerateTitle(_)
                    | ClientRequest::NewWorkspaceCreate(_)
                    | ClientRequest::WorkspaceCommentDraft(_)
            )
        });
        rules.refuse(
            |req| matches!(req, ClientRequest::TerminalFit(_)),
            ApiError::new(ErrorCode::Unsupported, "this test world keeps each terminal's seeded size"),
        );
    }
}

pub(super) fn pull_request_observations(
    world: &World,
) -> Vec<(protocol::model::WorkspaceId, Option<OwnPullRequest>, Option<protocol::model::RepositoryUnseen>)> {
    world
        .workspaces
        .iter()
        .map(|ws| {
            (
                ws.id.clone(),
                world.github_says.pull_requests.get(&ws.id).cloned(),
                world.github_says.unseen.get(&ws.id).cloned(),
            )
        })
        .collect()
}
