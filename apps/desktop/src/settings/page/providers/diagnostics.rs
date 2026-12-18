use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, Task,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::client::github_accounts::HubMachineLogins;
use protocol::model::{GhLogin, GhLoginWorks, GithubAccountId, MachineLogins, SshLogin};

use super::super::PageId;
use super::super::lists::heading;
use super::Asking;
use super::management::Editor;

/// Asked once as the page opens, since either can change at any time, and kept while it shows.
struct MachineRead {
    said: Said,
    /// It goes with the page.
    _reading: Option<Task<()>>,
}

enum Said {
    Asking,
    Read(MachineLogins),
    /// The hub couldn't say, or there's no hub to ask.
    Unsaid,
}

impl MachineRead {
    fn start(asking: Option<Asking>, cx: &mut Context<Self>) -> Self {
        let Some(asking) = asking else { return Self { said: Said::Unsaid, _reading: None } };
        let reading = asking.hub.ask(HubMachineLogins);
        let task = cx.spawn(async move |this, cx| {
            let answer = reading.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.said = answer.map_or(Said::Unsaid, Said::Read);
                cx.notify();
            });
        });
        Self { said: Said::Asking, _reading: Some(task) }
    }
}

struct Login {
    account: String,
    detail: String,
}

impl Said {
    fn login(&self) -> Login {
        let (gh, ssh) = match self {
            Self::Read(MachineLogins { gh, ssh }) => (gh, ssh),
            Self::Asking => return Login { account: "Checking…".into(), detail: "gh and SSH".into() },
            Self::Unsaid => return Login { account: "Couldn’t check".into(), detail: "gh and SSH".into() },
        };
        let key = match ssh {
            SshLogin::Key { username } => username.as_str(),
            SshLogin::NoKey => "No key",
            SshLogin::CouldntTell | SshLogin::Unknown => "Unknown",
        };
        let cli = match gh {
            Some(GhLogin::LoggedIn { username, .. }) => {
                if matches!(ssh, SshLogin::Key { .. }) && username.as_str().eq_ignore_ascii_case(key) {
                    return Login { account: username.to_string(), detail: "gh and SSH".into() };
                }
                username.as_str()
            }
            Some(GhLogin::NotInstalled) => return Login { account: key.into(), detail: "SSH key".into() },
            Some(GhLogin::LoggedOut) => "Not signed in",
            Some(GhLogin::Unknown) | None => "Unknown",
        };
        Login { account: format!("gh · {cli}"), detail: format!("SSH key · {key}") }
    }

    fn note(&self, project: bool) -> &'static str {
        let cli = match self {
            Self::Read(logins) => logins.gh.as_ref(),
            Self::Asking | Self::Unsaid => None,
        };
        match (project, cli) {
            (true, Some(GhLogin::NotInstalled)) => "Git works over HTTPS without gh.",
            (true, _) => "Git uses HTTPS. gh uses the same login.",
            (false, Some(GhLogin::NotInstalled)) => "Use local Git settings. The GitHub CLI isn’t installed.",
            (false, Some(GhLogin::LoggedOut)) => "Run gh auth login on the hub to sign in.",
            (false, Some(GhLogin::LoggedIn { works: GhLoginWorks::Refused, .. })) => {
                "GitHub refused the gh token. Run gh auth login again."
            }
            (false, _) => "Use this computer’s Git settings.",
        }
    }
}

fn hub_default(records: &Snapshot) -> Option<&GithubAccountId> {
    records.hub_settings()?.github.as_ref()?.account.as_ref()
}

fn project_login(records: &Snapshot) -> Login {
    let account = match hub_default(records) {
        None => "No account".to_owned(),
        Some(id) => records
            .github_account(id)
            .map_or_else(|| "Unavailable account".to_owned(), |account| records.github_username(account).to_string()),
    };
    Login { account, detail: "Hub default".into() }
}

fn summary(records: &Snapshot, managed: bool) -> String {
    let Some(default) = hub_default(records) else {
        if !managed {
            return "To use project accounts, choose a default in Git settings or an account in each project.".into();
        }
        return "Projects without an account can’t push to GitHub. Choose a default in Git settings.".into();
    };
    let mut custom = records.projects().iter().filter_map(|project| {
        let id = project.github_account.as_ref()?;
        (id != default).then_some((&project.name, id))
    });
    let Some((name, id)) = custom.next() else {
        return "Choose a different account in a project’s General settings.".into();
    };
    let count = 1 + custom.count();
    if count > 1 {
        return format!("{count} projects use other accounts. Review them in each project’s General settings.");
    }
    let Some(account) = records.github_account(id) else {
        return format!("The account for {name} is unavailable. Choose another in the project’s General settings.");
    };
    let login = records.github_username(account);
    if managed {
        format!("{name} uses {login}. Change its account in the project’s General settings.")
    } else {
        format!("With project accounts, {name} would use {login}.")
    }
}

impl Editor {
    pub(super) fn github_access(&self, window: &mut Window, cx: &mut App) -> Div {
        let key = format!("settings-providers-{}", self.within.provider.entity_id());
        let connection = self.asking.clone();
        let read = window.use_keyed_state(key, cx, move |_, cx| MachineRead::start(connection, cx));
        let machine = &read.read(cx).said;
        let within = self.within.clone();
        let git = look::button("local-git-settings", ButtonKind::Outlined, ControlSize::Regular, "Git settings")
            .on_click(move |_, window, cx| within.show_page(PageId::Git, window, cx));
        let tip = if self.local_github.is_some() {
            "Applies when local workspaces start or restart."
        } else {
            "This hub uses the computer’s login for local workspaces."
        };
        let title = heading("GitHub access", None, tip, Some(git.into_any_element()), window, cx);
        let managed = self.local_github.is_some_and(|(_, on)| on);
        let id = if matches!(machine, Said::Asking) || self.state.read(cx).feedback.busy() {
            "local-github-checking"
        } else if managed {
            "local-github-project"
        } else {
            "local-github-machine"
        };
        let mut choices = v_flex().gap(Space::XSmall).child(self.login_row(false, machine, window, cx));
        if self.local_github.is_some() {
            choices = choices.child(self.login_row(true, machine, window, cx));
        }
        let note = self.local_github.map(|_| {
            div()
                .pt(Space::Medium)
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(summary(&self.records, managed))
        });
        v_flex().child(title).child(div().id(id).test_support().child(choices)).children(note)
    }

    fn login_row(&self, project: bool, machine: &Said, window: &Window, cx: &App) -> look::ListRow {
        let host = if self.within.hub_name.is_empty() { "Hub computer" } else { self.within.hub_name.as_str() };
        let (id, icon, title, login) = if project {
            ("local-use-project", Lucide::Folder, "Project accounts", project_login(&self.records))
        } else {
            ("local-use-machine", Lucide::Laptop, host, machine.login())
        };
        let note = machine.note(project);
        let label = format!("{title}, {}, {}, {note}", login.account, login.detail);
        let active = self.local_github.is_some_and(|(_, on)| on) == project;
        let colors = look::colors(cx);
        let body = v_flex()
            .gap(Space::XSmall)
            .flex_1()
            .min_w_0()
            .child(div().emphasis().truncate().child(title.to_owned()))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(note));
        let names = v_flex()
            .gap(Space::XSmall)
            .items_end()
            .max_w(gpui_kit::relative(0.5))
            .child(div().truncate().child(login.account))
            .child(div().truncate().typeset(Type::Detail, window).text_color(colors.text_muted).child(login.detail));
        let check = Icon::new(Lucide::Check).sized(IconSize::Regular, window).text_color(colors.text);
        let item = h_flex()
            .gap(Space::Medium)
            .flex_1()
            .min_w_0()
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(body)
            .child(names)
            .child(check.opacity(if active { 1.0 } else { 0.0 }));
        let editor = self.clone();
        look::list_row(id, RowSize::Large)
            .wraps()
            .chosen(active)
            .listed(label)
            .off(self.disabled(cx) || !matches!(self.local_github, Some((Some(_), _))))
            .on_click(move |_, _, cx| editor.choose_github(project, cx))
            .child(item)
    }
}
