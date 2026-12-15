use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::{Anchor, App, Context, Div, ParentElement as _, SharedString, Window};
use protocol::client::github_accounts::{GithubLoginPreview, ProjectGithubSet};
use protocol::model::{GithubAccountId, Project, WorkspaceId};

use super::super::login_timing::Running;
use super::super::rows;
use super::words;

#[derive(Default)]
struct Choice {
    saving: bool,
    failure: Option<String>,
    running: Running,
}

impl Choice {
    fn save(
        &mut self,
        hub: &Hub,
        request: ProjectGithubSet,
        effective: Option<GithubAccountId>,
        cx: &mut Context<Self>,
    ) {
        if self.saving {
            return;
        }
        self.saving = true;
        self.failure = None;
        let applying = !request.apply_to.is_empty();
        if !applying {
            self.running = Running::default();
        }
        cx.notify();
        let reply = hub.ask(request);
        let hub = hub.clone();
        cx.spawn(async move |this, cx| {
            let answer = reply.recv().await;
            let _ = this.update(cx, |state, cx| {
                state.saving = false;
                match answer {
                    Ok(_) if applying => state.running = Running::default(),
                    Ok(project) => {
                        let preview = GithubLoginPreview::Project { project: project.id, account: effective };
                        state.running.check(preview, &hub, cx, |s| &mut s.running);
                    }
                    Err(error) => state.failure = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn request(project: &Project, account: Option<GithubAccountId>, apply_to: Vec<WorkspaceId>) -> ProjectGithubSet {
    ProjectGithubSet { project: project.id.clone(), expected: project.rev, account, apply_to }
}

struct Account {
    id: Option<GithubAccountId>,
    label: String,
    method: SharedString,
    works: bool,
}

fn accounts(records: &Snapshot, default: Option<&GithubAccountId>, cx: &App) -> Vec<Account> {
    let name =
        default.and_then(|id| records.github_account(id)).map(|account| records.github_username(account).to_string());
    let mut choices = vec![Account {
        id: None,
        label: "Hub default".to_owned(),
        method: name.unwrap_or_else(|| "No account".into()).into(),
        works: true,
    }];
    for account in records.github_accounts() {
        let held = account.held_login.as_ref();
        choices.push(Account {
            id: Some(account.id.clone()),
            label: records.github_username(account).to_string(),
            method: held.map_or_else(|| "Disconnected".into(), |h| words::connected_by(h.how)),
            works: words::Standing::of(held, look::now_ms(cx), cx).works(),
        });
    }
    choices
}

pub(in super::super) fn row(
    project: &Project,
    records: &Snapshot,
    hub: Option<&Hub>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let state = window.use_keyed_state(format!("project-github-{}", project.id), cx, |_, _| Choice::default());
    let disabled = hub.is_none() || state.read(cx).saving;
    let default = records.hub_settings().and_then(|s| s.github.as_ref()?.account.clone());
    let current = project.github_account.clone();
    let effective = current.clone().or_else(|| default.clone());
    let choices = accounts(records, default.as_ref(), cx);
    let chosen = choices.iter().find(|c| c.id == current);
    let label = chosen.map_or_else(|| "Unavailable account".into(), |c| format!("{}  ·  {}", c.label, c.method));
    let note = if current.is_some() && chosen.is_none_or(|c| !c.works) {
        "This account is unavailable. Choose another or reconnect it in Git."
    } else if choices.len() == 1 {
        "Connect an account in Git to use GitHub with this project."
    } else if effective.is_none() {
        "Choose an account for this project or set a default in Git."
    } else {
        "Use the hub default or choose a different account for agents in this project."
    };
    let picker = rows::select("project-github", label).off(disabled || (current.is_none() && choices.len() == 1)).menu(
        Anchor::TopRight,
        {
            let (project, hub, state) = (project.clone(), hub.cloned(), state.clone());
            move |mut menu, _, _| {
                for Account { id, label, method, works } in &choices {
                    let chosen = id == &current;
                    let (state, hub) = (state.clone(), hub.clone());
                    let save = request(&project, id.clone(), vec![]);
                    let effective = id.clone().or_else(|| default.clone());
                    menu = menu.row(
                        look::menu_row(label.clone())
                            .note(method.clone(), look::NoteKind::Detail)
                            .chosen(chosen)
                            .off(!*works)
                            .on_choose(move |_, cx| {
                                if !chosen && let Some(hub) = &hub {
                                    state.update(cx, |s, cx| s.save(hub, save.clone(), effective.clone(), cx));
                                }
                            }),
                    );
                }
                menu
            }
        },
    );
    let row = rows::setting("GitHub account", note, picker, window, cx);
    let preview = GithubLoginPreview::Project { project: project.id.clone(), account: effective.clone() };
    let (project, hub, apply) = (project.clone(), hub.cloned(), state.clone());
    let choice = state.read(cx);
    row.children(choice.failure.clone().map(|why| look::banner(look::BannerKind::Error).child(why))).children(
        choice.running.action(&preview, disabled, window, cx, move |ids, cx| {
            if let Some(hub) = &hub {
                let save = request(&project, effective.clone(), ids);
                apply.update(cx, |s, cx| s.save(hub, save, effective.clone(), cx));
            }
        }),
    )
}
