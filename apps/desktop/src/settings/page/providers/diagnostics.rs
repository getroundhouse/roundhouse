use client_core::records::Snapshot;
use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Task, Window, div, px,
};
use protocol::client::github_accounts::HubMachineLogins;
use protocol::model::{GhLogin, GhLoginWorks, MachineLogins, SshLogin};

use super::super::account_row::{self, Columns, Detail, Picture, Row, Tone};
use super::super::lists::{heading, list as rows_of, said_in_the_list};
use super::Asking;
use crate::names::THIS_MACHINE;
/// Room for `gh` or `SSH key`, and what else there is to say.
const COLUMNS: Columns = Columns { how: px(140.0), detail: px(200.0) };

/// Asked once as the page opens, since either can change at any time, and kept while it shows.
struct MachineRead {
    said: Said,
    /// It goes with the page.
    _reading: Option<Task<()>>,
}

#[derive(Clone)]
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

pub(super) fn hub_reads_as(records: &Snapshot) -> Option<String> {
    let default = records.hub_settings()?.github.as_ref()?.account.as_ref()?;
    let account = records.github_account(default)?;
    Some(records.github_username(account).to_string())
}

pub(super) fn local(
    hub_name: &str,
    records: &Snapshot,
    connection: Option<Asking>,
    key: String,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let read = window.use_keyed_state(key, cx, move |_, cx| MachineRead::start(connection, cx));
    let machine = read.read(cx).said.clone();
    let hub = hub_reads_as(records);
    let id =
        |part: &str| SharedString::from(format!("providers-{}-{part}", THIS_MACHINE.to_lowercase().replace(' ', "-")));
    let host = if hub_name.is_empty() { "this hub" } else { hub_name };
    let says = format!("Agents use the Git configuration, gh login and SSH key on {host}.");
    let heading = heading("Local GitHub access", None, says, None, window, cx).max_w(super::super::layout::HELP);
    let list = rows_of(cx);
    let list = match machine {
        Said::Read(MachineLogins { gh, ssh }) => {
            let gh_name = match &gh {
                Some(GhLogin::LoggedIn { username, .. }) => Some(username.to_string()),
                _ => None,
            };
            let warning = gh_warning(gh.as_ref()).map(|said| div().py(look::Space::Large).child(said.draw(window, cx)));
            list.children(warning)
                .child(account_row::row(gh_row(id("gh"), gh.as_ref()), COLUMNS, window, cx))
                .child(account_row::row(ssh_row(id("ssh"), &ssh, gh_name.as_deref()), COLUMNS, window, cx))
        }
        Said::Asking => list.child(said_in_the_list("providers-machine-asking", asking().into(), window, cx)),
        Said::Unsaid => list.child(said_in_the_list("providers-machine-unsaid", unsaid().into(), window, cx)),
    };
    let hub = said_in_the_list("providers-hub-reads-as", hub_line(hub.as_deref()).into(), window, cx);
    v_flex().child(heading).child(list.child(hub)).into_any_element()
}
/// What's said while the hub hasn't said who `gh` and the SSH key here are. *Unconfirmed.*
fn asking() -> String {
    "Checking the hub’s gh login and SSH key…".to_string()
}

/// What's said when the hub couldn't say who they are. *Unconfirmed.*
fn unsaid() -> String {
    "Roundhouse couldn’t read the hub’s gh login and SSH key.".to_string()
}

/// `None` when the hub couldn't tell.
fn gh_row(id: SharedString, gh: Option<&GhLogin>) -> Row {
    let (picture, name, detail) = match gh {
        Some(GhLogin::LoggedIn { username, works }) => {
            let detail = (*works == GhLoginWorks::Refused)
                .then(|| Detail::Said("GitHub refused its token".to_string(), Tone::Problem));
            (Picture::of(username.as_str()), username.to_string(), detail)
        }
        Some(GhLogin::LoggedOut) => (
            Picture::Nobody,
            "Not logged in".to_string(),
            Some(Detail::Said("Run gh auth login".into(), Tone::Problem)),
        ),
        Some(GhLogin::NotInstalled) => {
            (Picture::Nobody, "No gh".to_string(), Some(Detail::Said("Install gh".into(), Tone::Problem)))
        }
        None => (Picture::Nobody, "Couldn't tell".to_string(), None),
        Some(GhLogin::Unknown) => (Picture::Nobody, "Unknown".to_string(), None),
    };
    let nobody = matches!(picture, Picture::Nobody);
    Row {
        id,
        picture,
        name,
        dim: nobody,
        default: false,
        how: Some("gh".into()),
        detail,
        menu: None,
        card: None,
        under: Vec::new(),
    }
}

fn ssh_row(id: SharedString, ssh: &SshLogin, gh: Option<&str>) -> Row {
    let (picture, name, detail) = match ssh {
        SshLogin::Key { username } => {
            let differs = gh.is_some_and(|gh| !gh.eq_ignore_ascii_case(username.as_str()));
            let detail = differs.then(|| Detail::Said("Not gh's account".to_string(), Tone::Warning));
            (Picture::of(username.as_str()), username.to_string(), detail)
        }
        SshLogin::NoKey => (
            Picture::Nobody,
            "No SSH key for GitHub".to_string(),
            Some(Detail::Said("Pushes go as git is set up".to_string(), Tone::Plain)),
        ),
        SshLogin::CouldntTell => (Picture::Nobody, "Couldn't tell".to_string(), None),
        SshLogin::Unknown => (Picture::Nobody, "Unknown".to_string(), None),
    };
    let nobody = matches!(picture, Picture::Nobody);
    Row {
        id,
        picture,
        name,
        dim: nobody,
        default: false,
        how: Some("SSH key".into()),
        detail,
        menu: None,
        card: None,
        under: Vec::new(),
    }
}

fn gh_warning(gh: Option<&GhLogin>) -> Option<StatusBox> {
    let detail = match gh? {
        GhLogin::LoggedOut => "Run gh auth login in a terminal here. Their pushes still go as git is set up here.",
        GhLogin::NotInstalled => "Install gh, then run gh auth login. Their pushes still go as git is set up here.",
        GhLogin::LoggedIn { works: GhLoginWorks::Refused, .. } => {
            "GitHub refused gh's token. Run gh auth login again. Their pushes still go as git is set up here."
        }
        GhLogin::LoggedIn { .. } | GhLogin::Unknown => return None,
    };
    Some(StatusBox {
        id: "providers-gh-unusable",
        icon: Lucide::TriangleAlert,
        tone: client_ui::Tone::Problem,
        lead: Some("Agents here can't use gh.".into()),
        detail: detail.into(),
        progress: None,
        action: None,
    })
}

fn hub_line(hub: Option<&str>) -> String {
    match hub {
        Some(hub) => format!("The hub default is {hub}. Projects can choose a different account for pull requests."),
        None => "Choose a default account in Git or select one in the project’s General settings.".into(),
    }
}
