use client_core::Data;
use client_core::records::Snapshot;
use client_ui::use_query;
use gpui_kit::{App, InteractiveElement as _, IntoElement, ParentElement as _, TestSupportExt as _, Window, div};
use protocol::model::{GhLogin, GhLoginWorks, GithubAccountId, MachineLogins, SshLogin};

use super::credentials::{Login, Service};
use super::management::Editor;

/// Their account, if they agree on one, and what to say of them.
fn on_the_machine(logins: &Data<MachineLogins>) -> (Option<String>, String) {
    const GIT: &str = "Uses this computer’s Git settings.";
    let MachineLogins { gh, ssh } = match logins {
        Data::Ready(logins) => logins,
        Data::Waiting => return (None, GIT.into()),
        Data::Failed(_) => return (None, format!("{GIT} Couldn’t check its logins.")),
    };
    let key = match ssh {
        SshLogin::Key { username } => Some(username.as_str()),
        SshLogin::NoKey | SshLogin::CouldntTell => None,
    };
    let (cli, problem) = match gh {
        Some(GhLogin::LoggedIn { username, works: GhLoginWorks::Refused }) => {
            (Some(username.as_str()), Some("GitHub refused the gh token. Run gh auth login again."))
        }
        Some(GhLogin::LoggedIn { username, .. }) => (Some(username.as_str()), None),
        Some(GhLogin::LoggedOut) => (None, Some("gh isn’t signed in. Run gh auth login on the hub.")),
        Some(GhLogin::NotInstalled) => {
            (None, Some("Uses this computer’s Git settings. The GitHub CLI isn’t installed."))
        }
        None => (None, None),
    };
    let (account, note) = match (cli, key) {
        (Some(cli), Some(key)) if !cli.eq_ignore_ascii_case(key) => (None, format!("gh uses {cli}. SSH uses {key}.")),
        (Some(cli), None) if *ssh == SshLogin::NoKey => {
            (Some(cli), format!("gh uses {cli}. GitHub accepted no SSH key."))
        }
        (cli, key) => (cli.or(key), GIT.into()),
    };
    (account.map(str::to_owned), problem.map_or(note, str::to_owned))
}

fn hub_default(records: &Snapshot) -> Option<&GithubAccountId> {
    records.hub_settings()?.github.as_ref()?.account.as_ref()
}

fn default_account(records: &Snapshot) -> String {
    let Some(id) = hub_default(records) else { return "No account".into() };
    records
        .github_account(id)
        .map_or_else(|| "Unavailable account".into(), |account| records.github_username(account).to_string())
}

fn of_projects(records: &Snapshot) -> String {
    let Some(default) = hub_default(records) else {
        return "Projects without an account can’t push to GitHub. Choose a default in Git settings.".into();
    };
    let mut custom = records.projects().iter().filter_map(|project| {
        let id = project.github_account.as_ref()?;
        (id != default).then_some((&project.name, id))
    });
    let Some((name, id)) = custom.next() else {
        return "Projects can choose another account.".into();
    };
    let others = custom.count();
    if others > 0 {
        return format!("{} projects use other accounts.", others + 1);
    }
    match records.github_account(id) {
        Some(account) => format!("{name} uses {}.", records.github_username(account)),
        None => format!("The account for {name} is unavailable. Choose another in the project’s Credentials settings."),
    }
}

impl Editor {
    pub(super) fn github(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let key = format!("settings-providers-{}", self.within.provider.entity_id());
        let logins = use_query(key, self.within.github_logins.machine_logins(), window, cx);
        let logins = logins.read(cx);
        let id = if *logins == Data::Waiting {
            "local-github-checking"
        } else if self.local_github.as_ref().is_some_and(|setting| setting.on) {
            "local-github-project"
        } else {
            "local-github-machine"
        };
        let (account, note) = on_the_machine(logins);
        let service = Service {
            id: "local-github",
            name: "GitHub",
            of_projects: self.local_github.as_ref(),
            machine: Login { whose: self.machine(), account, note },
            projects: Login {
                whose: "Project accounts".into(),
                account: Some(default_account(&self.records)),
                note: of_projects(&self.records),
            },
        };
        div().id(id).test_support().child(self.service(service, window, cx))
    }
}
