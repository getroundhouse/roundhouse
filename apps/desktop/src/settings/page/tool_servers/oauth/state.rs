use client_core::Round;
use client_core::mcp_oauth::{Connection, Draft, SERVERS_CHANGED, problem};
use gpui_kit::{Context, Task, Window};
use protocol::client::mcp_oauth::{Change, Clients, Manage, Problem, Review, Saved, Target};
use protocol::model::{Rev, ToolServerId};

use super::super::form::Of;
use super::super::going::FormStands;
use super::super::words;
use super::{Kept, Screen};

#[derive(Default)]
pub(in super::super) struct OAuth {
    pub(in super::super) clients: Vec<Saved>,
    pub(super) draft: Option<Draft>,
    pub(super) screens: Vec<Screen>,
    pub(super) problem: Option<String>,
    pub(super) saving: Option<Task<()>>,
    pub(in super::super) checking: Option<Task<()>>,
    loaded: Option<(Round, Vec<(ToolServerId, Rev)>)>,
    pub(super) loading: Option<Task<()>>,
}

impl OAuth {
    pub(in super::super) fn showing(&self) -> bool {
        !self.screens.is_empty()
    }

    pub(in super::super) fn reset(&mut self) {
        self.checking = None;
        self.saving = None;
        self.problem = None;
        self.draft = None;
        self.screens.clear();
    }
}

impl Kept {
    pub(in super::super) fn has_oauth(&self) -> bool {
        self.asking.as_ref().is_some_and(|a| a.hub.has_mcp_oauth())
    }

    pub(in super::super) fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else {
            self.oauth.loaded = None;
            return;
        };
        if !self.has_oauth() {
            return;
        }
        let version =
            (asking.hub.round(), self.records.tool_servers_in(&self.project).map(|s| (s.id.clone(), s.rev)).collect());
        if self.oauth.loaded.as_ref() == Some(&version) {
            return;
        }
        self.oauth.loaded = Some(version);
        let hub = asking.hub.clone();
        let project = self.project.id.clone();
        self.oauth.loading = Some(cx.spawn(async move |this, cx| {
            let answer = hub.oauth_clients(project).recv().await;
            let _ = this.update(cx, |this, cx| {
                this.oauth.loading = None;
                match answer {
                    Ok(Clients::List(list)) => this.oauth.clients = list,
                    Ok(Clients::Failed(why)) => this.oauth.problem = Some(problem(why).into()),
                    Err(e) if matches!(this.oauth.screens.last(), Some(Screen::Providers)) => {
                        this.oauth.problem = Some(words::couldnt("load OAuth clients", &e));
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        }));
    }

    pub(in super::super) fn directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.oauth.reset();
        self.oauth.loaded = None;
        self.refresh_clients(cx);
        self.oauth.screens.push(Screen::Providers);
        let kept = cx.entity();
        look::open_dialog(window, cx, move |window, cx| super::draw(&kept, window, cx));
        cx.notify();
    }

    pub(in super::super) fn inspect(&mut self, direct: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_review(cx) {
            return;
        }
        let Some((form, asking)) = self.form.as_mut().zip(self.asking.as_ref()) else {
            return;
        };
        let server = match &form.of {
            Of::New(id) => id.clone(),
            Of::Had(was) => was.id.clone(),
        };
        let target = Target {
            project: self.project.id.clone(),
            server,
            name: form.name.value(cx),
            url: form.url.value(cx),
            existing: form.had().map(|s| s.rev),
        };
        if let Some(draft) = self.oauth.draft.as_ref().filter(|d| d.target == target) {
            self.proceed(draft.clone(), direct, window, cx);
            cx.notify();
            return;
        }
        form.stands = FormStands::Open;
        let asked = asking.hub.inspect_oauth(target.clone());
        self.oauth.checking = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = asked.recv().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.oauth.checking = None;
                this.reviewed(target, answer, direct, window, cx);
            });
        }));
        cx.notify();
    }

    pub(in super::super) fn can_review(&self, cx: &gpui_kit::App) -> bool {
        self.has_oauth()
            && self.can_ask()
            && self.oauth.checking.is_none()
            && self.signing_in.read(cx).blocking().is_none()
            && self
                .form
                .as_ref()
                .is_some_and(|f| !f.stands.is_waiting() && f.filled(cx) && self.conflict(f, cx).is_none())
    }

    fn reviewed(
        &mut self,
        target: Target,
        answer: client_core::Result<Review>,
        direct: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let connection = if form.does(cx) == client_core::tool_server_edits::Does::SignIn {
            Connection::New
        } else {
            Connection::Again
        };
        let reviewed = answer
            .map_err(|e| words::couldnt("check OAuth settings", &e))
            .and_then(|review| Draft::reviewed(target, review, connection));
        match reviewed {
            Ok(draft) => self.proceed(draft, direct, window, cx),
            Err(why) => form.stands = FormStands::Refused(why),
        }
        cx.notify();
    }

    fn proceed(&mut self, draft: Draft, direct: bool, window: &mut Window, cx: &mut Context<Self>) {
        if direct && draft.ready() && !draft.supplied() {
            self.launch(draft, window, cx);
        } else {
            self.show_review(draft, None);
        }
    }

    pub(in super::super) fn show_review(&mut self, draft: Draft, why: Option<String>) {
        self.oauth.reset();
        if let Some(form) = &mut self.form {
            form.stands = FormStands::Open;
        }
        self.oauth.draft = Some(draft);
        self.oauth.problem = why;
        self.oauth.screens.push(Screen::Settings);
    }

    pub(super) fn launch(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let to = form.signs_in_to(&self.project.id, cx);
        if self.signing_in.update(cx, |signing, cx| signing.start_with(to, Some(draft), cx)) {
            self.close_form(window, cx);
        }
    }

    pub(super) fn manage(&mut self, app: Saved, change: Change, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else {
            return;
        };
        let hub = asking.hub.clone();
        let project = self.project.id.clone();
        let request =
            Manage { project: project.clone(), revision: app.revision, registration: app.registration.clone(), change };
        let asked = hub.manage_oauth(request);
        self.oauth.loading = None;
        self.oauth.saving = Some(cx.spawn(async move |this, cx| {
            let answer = asked.recv().await;
            let changed = matches!(answer, Ok(Clients::Failed(Problem::Changed)));
            let answer = if changed { hub.oauth_clients(project).recv().await } else { answer };
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.oauth;
                state.saving = None;
                match answer {
                    Ok(Clients::List(list)) => state.managed(&app, list, changed),
                    Ok(Clients::Failed(why)) => state.problem = Some(problem(why).into()),
                    Err(e) => state.problem = Some(words::couldnt("update this OAuth client", &e)),
                }
                cx.notify();
            });
        }));
    }
}

impl OAuth {
    fn managed(&mut self, app: &Saved, list: Vec<Saved>, changed: bool) {
        if let Some(draft) = &mut self.draft {
            draft.refresh(&list);
        }
        self.clients = list;
        if changed {
            let current = self.clients.iter().find(|c| c.registration == app.registration);
            if let Some(current) = current.filter(|c| c.servers != app.servers) {
                if let [.., Screen::Edit { client, .. }, _] = self.screens.as_mut_slice() {
                    *client = current.clone();
                }
                if let Some(Screen::Replace { client, .. }) = self.screens.last_mut() {
                    *client = current.clone();
                    self.problem = Some(SERVERS_CHANGED.into());
                    return;
                }
                if matches!(self.screens.last(), Some(Screen::Remove(_))) {
                    self.screens.pop();
                    return;
                }
            }
            self.problem = Some(problem(Problem::Changed).into());
        }
        if self.draft.is_some() {
            self.screens.truncate(1);
        } else {
            let still_here = self.clients.iter().any(|c| c.registration.issuer == app.registration.issuer);
            self.screens.truncate(if still_here { 2 } else { 1 });
        }
    }
}
