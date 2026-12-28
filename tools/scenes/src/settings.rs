//! Real Settings pages with fixed inputs for states like the reply from a sign-in browser.
use std::rc::Rc;
use std::sync::Arc;

use client_core::records::{HubRecords, Snapshot};
use client_ui::chatgpt::Panel;
use desktop::settings_pages::{AccountForm, AgentPage, Agents, Login, MachineLogin, Machines};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window, div,
    px, size,
};
use look::{Space, Type, Typeset as _};
use protocol::client::account_limits::Heard;
use protocol::model::{AgentKind, Reserve};
use spec_screens::Picture;
use test_hub::NOW_MS;

use crate::fixtures as worlds;

pub fn snapshot(list: protocol::model::Records) -> Snapshot {
    let mut records = HubRecords::default();
    records.apply_list(list);
    records.snapshot()
}

struct Page<V: Render>(gpui_kit::Entity<V>);

impl<V: Render> Render for Page<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let surface =
            div().size_full().p(Space::XXLarge).bg(colors.pane).typeset(Type::Body, window).text_color(colors.text);
        surface.child(self.0.clone())
    }
}

#[expect(clippy::expect_used, reason = "a failed drawing invalidates the fixture")]
pub fn draw<V: Render>(text: &Arc<dyn PlatformTextSystem>, width: f32, height: f32, view: V) -> Picture {
    let mut cx = headless::app(look::Combination::COMPUTER, text, desktop::Assets);
    headless::draw(&mut cx, size(px(width), px(height)), move |cx| {
        look::hold_still(NOW_MS, cx);
        Page(cx.new(|_| view))
    })
    .expect("draw the Settings page")
}

#[derive(Clone, Copy)]
pub enum Edit {
    Token,
    Reserve,
    Plan(Panel<'static>),
}

pub struct Logins {
    pub records: Snapshot,
    pub limits: Heard,
    pub agent: AgentKind,
    pub page: AgentPage,
    pub edit: Option<Edit>,
    pub machines: Vec<MachineLogin>,
}

impl Render for Logins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let token = window.use_keyed_state("token", cx, |window, cx| {
            InputState::new(window, cx).masked(true).default_value("made-up-token")
        });
        let name = window
            .use_keyed_state("name", cx, |window, cx| InputState::new(window, cx).default_value("Build machines"));
        let form = self.edit.map(|edit| match edit {
            Edit::Token => {
                AccountForm::Token { token: &token, name: (self.page == AgentPage::Connect).then_some(&name) }
            }
            Edit::Reserve => AccountForm::Reserve(Reserve::new(25)),
            Edit::Plan(plan) => AccountForm::ChatGpt(plan),
        });
        let agents = agents::descriptions();
        let defaults = self.records.hub_settings().and_then(|s| s.account_defaults.as_deref()).unwrap_or_default();
        let page = Agents {
            records: &self.records,
            limits: &self.limits,
            agents: &agents,
            agent: self.agent,
            machines: &self.machines,
            defaults,
            page: &self.page,
            local: true,
            skip_checks: Some(false),
            credit_models: Some(false),
            codex_apps: Some(false),
            now_ms: NOW_MS,
            disabled: false,
            handle: Rc::new(|_, _, _| {}),
        };
        page.draw(window.viewport_size().width - look::Space::XXLarge.size() * 2.0, form, window, cx)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum State {
    SignIn(Panel<'static>),
    LocalOnly,
    RemoteOnly,
}

pub(crate) const PAGES: &[(&str, State)] = &[
    ("settings-pages/chatgpt-first", State::SignIn(Panel::Connect)),
    ("settings-pages/chatgpt-browser", State::SignIn(Panel::Waiting)),
    ("settings-pages/chatgpt-declined", State::SignIn(Panel::Declined)),
    ("settings-pages/chatgpt-connected", State::SignIn(Panel::Confirm("ada@example.com"))),
    ("settings-pages/chatgpt-renew", State::SignIn(Panel::Renew("ada@example.com"))),
    ("settings-pages/machines-local", State::LocalOnly),
    ("settings-pages/machines-away", State::RemoteOnly),
];

impl State {
    pub(crate) fn draw(self, text: &Arc<dyn PlatformTextSystem>) -> Picture {
        match self {
            Self::SignIn(panel) => draw(text, 872.0, 600.0, sign_in(panel)),
            Self::LocalOnly => draw(text, 800.0, 390.0, machines(true)),
            Self::RemoteOnly => draw(text, 800.0, 660.0, machines(false)),
        }
    }
}

#[expect(clippy::unwrap_used, reason = "the test hub supplies both defaults")]
fn sign_in(panel: Panel<'static>) -> Logins {
    let hub = worlds::with_plan();
    let mut state = hub.connect("plans").unwrap().records().unwrap();
    let page = if matches!(panel, Panel::Renew(_)) {
        AgentPage::Login(Login::Hub("codex-login-0001".into()))
    } else {
        state.accounts.retain(|a| a.login_agent != Some(AgentKind::Codex));
        state.hub_settings.as_mut().unwrap().account_defaults.as_mut().unwrap().retain(|d| d.agent != AgentKind::Codex);
        AgentPage::Connect
    };
    Logins {
        records: snapshot(state),
        limits: hub.limits(),
        agent: AgentKind::Codex,
        page,
        edit: Some(Edit::Plan(panel)),
        machines: vec![],
    }
}

#[expect(clippy::unwrap_used, reason = "the machine list comes from the fixture hub")]
fn machines(local: bool) -> ProjectMachines {
    let hub = worlds::shared();
    let mut list = hub.connect("machines").unwrap().records().unwrap();
    list.providers.retain(|p| p.name.is_local() == local);
    if local {
        list.providers[0].is_default = true;
    }
    ProjectMachines(snapshot(list))
}

pub struct ProjectMachines(pub Snapshot);

impl Render for ProjectMachines {
    #[expect(clippy::unwrap_used, reason = "the test hub supplies this project")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let records = &self.0;
        let width = window.viewport_size().width - Space::XXLarge.size() * 2.0;
        let hub = "Mac Studio";
        let project = records.projects().iter().find(|p| p.name == "roundhouse").unwrap();
        let machines = Machines {
            providers: &records.provider_configurations(),
            project,
            hub,
            disabled: false,
            handle: Rc::new(|_, _, _| {}),
        };
        machines.draw(width, window, cx, |provider| {
            let size = if provider.name.as_str() == "remote" { "4 CPUs  ·  8 GiB" } else { "Provider default" };
            Some((size.into(), "Not built"))
        })
    }
}
