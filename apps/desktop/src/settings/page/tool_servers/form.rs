//! A key is handed to the hub and kept nowhere else. It's in its field until the server is added or saved, or the
//! dialog is closed.

use client_core::mcp_catalog::{Search, Service, search};
use client_core::new_tool_server_id;
use client_core::tool_server_edits::{Does, Edit, Sent, Typed, TypedAuth, Way};
use client_ui::mcp_catalog::PROMPT;
use gpui_kit::{App, Context, Window};
use protocol::client::project_tool_servers::ProjectToolServerAdd;
use protocol::client::tool_server_checks::ToolServerToCheck;
use protocol::client::tool_servers::ToolServerEdit;
use protocol::model::{ProjectId, ToolServer, ToolServerAuth, ToolServerId, ToolServerKey};

use super::super::field::Field;
use super::going::FormStands;
use super::kept::Kept;
use super::words;
use crate::tool_sign_in::{EditedServer, NewServer, SignInTo};

pub(super) enum Page {
    Browse(Search),
    Connect { service: &'static Service, query: String },
    Details,
}

pub(super) struct Form {
    pub(super) page: Page,
    pub(super) of: Of,
    pub(super) url: Field,
    pub(super) name: Field,
    pub(super) auth: AuthFields,
    pub(super) stands: FormStands,
}

#[derive(Clone)]
pub(super) enum Of {
    /// Its ID is chosen as the dialog opens, so adding it again, as when the hub's answer was lost, is the same server.
    New(ToolServerId),
    /// A server the hub has, as it was when the dialog opened, which what's typed is held against.
    Had(Box<ToolServer>),
}

pub(super) enum AuthFields {
    SignIn,
    /// A header and a key, whose field shows it masked.
    Key {
        header: Field,
        key: Field,
    },
    Neither,
}

impl AuthFields {
    pub(super) fn way(&self) -> Way {
        match self {
            AuthFields::SignIn => Way::SignIn,
            AuthFields::Key { .. } => Way::Key,
            AuthFields::Neither => Way::Neither,
        }
    }

    fn typed(&self, cx: &App) -> TypedAuth {
        match self {
            AuthFields::SignIn => TypedAuth::SignIn,
            AuthFields::Key { header, key } => {
                TypedAuth::Key { header: header.value(cx), key: ToolServerKey::new(key.value(cx)) }
            }
            AuthFields::Neither => TypedAuth::Neither,
        }
    }
}

impl Form {
    fn typed(&self, cx: &App) -> Typed {
        Typed { name: self.name.value(cx), url: self.url.value(cx), auth: self.auth.typed(cx) }
    }

    pub(super) fn had(&self) -> Option<&ToolServer> {
        match &self.of {
            Of::Had(was) => Some(was),
            Of::New(_) => None,
        }
    }

    pub(super) fn edit(&self, cx: &App) -> Option<Edit> {
        self.had().map(|was| self.typed(cx).edit_of(was))
    }

    fn edited(&self, was: &ToolServer, cx: &App) -> EditedServer {
        EditedServer { was: was.clone(), name: self.name.value(cx), url: self.url.value(cx) }
    }

    pub(super) fn does(&self, cx: &App) -> Does {
        self.typed(cx).does(self.had())
    }

    pub(super) fn filled(&self, cx: &App) -> bool {
        self.has_details() && self.typed(cx).is_complete(self.had())
    }

    pub(super) fn has_details(&self) -> bool {
        match &self.page {
            Page::Browse(found) => *found == Search::Custom,
            Page::Connect { .. } | Page::Details => true,
        }
    }

    pub(super) fn signs_in_to(&self, project: &ProjectId, cx: &App) -> SignInTo {
        match &self.of {
            Of::New(id) => SignInTo::New(NewServer {
                project: project.clone(),
                id: id.clone(),
                name: self.name.value(cx),
                url: self.url.value(cx),
            }),
            Of::Had(was) => SignInTo::Edited(self.edited(was, cx)),
        }
    }

    /// What to save: only what's changed of a server the hub has. `None` for a server to add by signing in to it, which
    /// is the person's to approve first.
    pub(super) fn to_save(&self, project: &ProjectId, cx: &App) -> Option<ToolServerToCheck> {
        let typed = self.typed(cx);
        Some(match &self.of {
            Of::New(id) => ToolServerToCheck::AddToProject(ProjectToolServerAdd {
                project: project.clone(),
                add: typed.added(id)?,
            }),
            Of::Had(was) => {
                let Sent { name, url, auth } = typed.edit_of(was).into_sent();
                ToolServerToCheck::Edit(ToolServerEdit { id: was.id.clone(), name, url, auth, saved_anyway: false })
            }
        })
    }

    pub(super) fn is_asked(&self, cx: &App) -> bool {
        self.typed(cx).is_asked(self.had())
    }
}

impl Kept {
    pub(super) fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auth = AuthFields::SignIn;
        self.open_form(Of::New(new_tool_server_id()), [String::new(), String::new()], auth, None, window, cx);
    }

    pub(super) fn open_edit(&mut self, server: &ToolServer, window: &mut Window, cx: &mut Context<Self>) {
        let auth = match &server.auth {
            ToolServerAuth::SignIn { .. } => AuthFields::SignIn,
            ToolServerAuth::Key { header } => key_fields(header.as_str(), true, window, cx),
            ToolServerAuth::Neither => AuthFields::Neither,
            // It has no Edit.
            ToolServerAuth::Unknown => return,
        };
        let typed = [server.name.to_string(), server.url.as_str().to_owned()];
        self.open_form(Of::Had(Box::new(server.clone())), typed, auth, None, window, cx);
    }

    /// Opens the dialog a sign-in to `to` was started from, with what was typed in it, and `why` that came to nothing.
    /// One to sign in to again was started from none.
    pub(super) fn open_sign_in_refused(
        &mut self,
        to: SignInTo,
        why: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (of, typed) = match to {
            SignInTo::New(NewServer { id, name, url, .. }) => (Of::New(id), [name, url]),
            SignInTo::Edited(EditedServer { was, name, url }) => (Of::Had(Box::new(was)), [name, url]),
            SignInTo::Again { .. } => return,
        };
        self.open_form(of, typed, AuthFields::SignIn, Some(why), window, cx);
    }

    fn open_form(
        &mut self,
        of: Of,
        [name, url]: [String; 2],
        auth: AuthFields,
        refused: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browse = matches!(of, Of::New(_)) && refused.is_none();
        let page = if browse { Page::Browse(search(&url)) } else { Page::Details };
        let url = Field::new(
            window,
            cx,
            |input| input.default_value(url).placeholder(if browse { PROMPT } else { "" }),
            Kept::go,
        )
        .on_change(window, cx, Kept::address_changed);
        let name = Field::new(
            window,
            cx,
            |input| input.default_value(name).placeholder(if browse { "Name in this project" } else { "" }),
            Kept::go,
        )
        .on_change(window, cx, Kept::typed);
        let stands = refused.map_or(FormStands::Open, FormStands::Refused);
        let form = Form { page, of, url, name, auth, stands };
        let focus = if browse { form.url.input.clone() } else { form.name.input.clone() };
        self.oauth.reset();
        self.form = Some(form);
        let kept = cx.entity();
        look::open_dialog(window, cx, move |window, cx| super::dialog::draw(&kept, window, cx));
        focus.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn pick(&mut self, service: &'static Service, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else { return };
        let query = form.url.value(cx);
        form.page = Page::Connect { service, query };
        form.auth = AuthFields::SignIn;
        form.stands = FormStands::Open;
        form.url.input.update(cx, |input, cx| input.set_value(service.url, window, cx));
        form.name.input.update(cx, |input, cx| input.set_value(service.project_name(), window, cx));
        self.oauth.reset();
        if self.form.as_ref().is_some_and(|form| self.conflict(form, cx).is_some()) {
            self.edit_details(window, cx);
        }
        cx.notify();
    }

    pub(super) fn edit_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else { return };
        form.page = Page::Details;
        form.name.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else { return };
        let Page::Connect { query, .. } = &form.page else { return };
        self.oauth.reset();
        form.stands = FormStands::Open;
        form.name.input.update(cx, |input, cx| input.set_value("", window, cx));
        form.url.input.update(cx, |input, cx| {
            input.set_value(query.clone(), window, cx);
            input.focus(window, cx);
        });
        form.page = Page::Browse(search(query));
        cx.notify();
    }

    fn address_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form
            && let Page::Browse(found) = &mut form.page
        {
            let next = search(&form.url.value(cx));
            if *found == Search::Custom && next != Search::Custom {
                form.auth = AuthFields::SignIn;
                form.stands = FormStands::Open;
                form.name.input.update(cx, |input, cx| input.set_value("", window, cx));
            }
            *found = next;
        }
        self.typed(window, cx);
    }

    /// The name and the URL stay, and what was typed for another way goes.
    pub(super) fn choose(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref().filter(|form| !form.stands.is_waiting() && form.auth.way() != way) else {
            return;
        };
        // As it was, for the way the server already knows the person.
        let had = match &form.of {
            Of::Had(was) => match &was.auth {
                ToolServerAuth::Key { header } => Some(header.as_str().to_owned()),
                ToolServerAuth::SignIn { .. } | ToolServerAuth::Neither | ToolServerAuth::Unknown => None,
            },
            Of::New(_) => None,
        };
        self.oauth.reset();
        let auth = match way {
            Way::SignIn => AuthFields::SignIn,
            Way::Key => key_fields(had.as_deref().unwrap_or(words::HEADER), had.is_some(), window, cx),
            Way::Neither => AuthFields::Neither,
        };
        if let Some(form) = self.form.as_mut() {
            form.auth = auth;
            form.stands.way_chosen();
        }
        self.say_whether_kept(window, cx);
        cx.notify();
    }

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.oauth.reset();
        if let Some(form) = self.form.as_mut() {
            form.stands.field_changed();
        }
        self.say_whether_kept(window, cx);
        cx.notify();
    }

    /// There isn't one to keep for another server.
    pub(super) fn say_whether_kept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref() else { return };
        let AuthFields::Key { key, .. } = &form.auth else { return };
        let keeps = form.edit(cx).is_some_and(|edit| edit.keeps_a_key());
        let says = if keeps { words::KEPT } else { "" };
        key.input.clone().update(cx, |input, cx| input.set_placeholder(says, window, cx));
    }
}

fn key_fields(header: &str, kept: bool, window: &mut Window, cx: &mut Context<Kept>) -> AuthFields {
    let header = header.to_owned();
    let header =
        Field::new(window, cx, |input| input.default_value(header), Kept::go).on_change(window, cx, Kept::typed);
    let key = Field::token(window, cx, Kept::go).on_change(window, cx, Kept::typed);
    if kept {
        key.input.update(cx, |input, cx| input.set_placeholder(words::KEPT, window, cx));
    }
    AuthFields::Key { header, key }
}
