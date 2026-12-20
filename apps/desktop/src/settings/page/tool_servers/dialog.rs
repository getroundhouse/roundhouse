use client_core::tool_server_checks;
use client_core::tool_server_edits::{self, Does, Way};
use client_ui::mcp_catalog::{self, Catalog, PERMISSIONS};
use client_ui::mcp_oauth::problem;
use gpui_kit::{
    App, Entity, InteractiveElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    TestSupportExt as _, Window, div,
};
use look::{BannerKind, ButtonKind, ControlSize, Dialog, DialogWidth};
use protocol::model::ToolServerUrl;

use super::super::field::{Field, setting_field};
use super::form::{AuthFields, Form, Page};
use super::going::FormStands;
use super::kept::Kept;
use super::words;
use crate::waiting_line::waiting_line;

pub(super) fn draw(kept: &Entity<Kept>, window: &Window, cx: &App) -> Dialog {
    let page = kept.read(cx);
    if page.oauth.showing() {
        return super::oauth::draw(kept, window, cx);
    }
    let Some(form) = &page.form else { return look::dialog("MCP server") };
    let close = kept.clone();
    let mut dialog = setup(kept, form, window, cx).on_close(move |_, cx| {
        close.update(cx, |page, cx| {
            page.form = None;
            page.oauth.reset();
            cx.notify();
        });
    });
    if matches!(form.page, Page::Connect { .. }) {
        let back = kept.clone();
        dialog = dialog.answer(
            mcp_catalog::back().on_click(move |_, window, cx| back.update(cx, |page, cx| page.browse(window, cx))),
        );
    } else {
        dialog = dialog.closes(mcp_catalog::cancel());
    }
    if !form.has_details() {
        return dialog.on_confirm(|_, _| false);
    }
    actions(kept, form, dialog, cx)
}

fn setup(kept: &Entity<Kept>, form: &Form, window: &Window, cx: &App) -> Dialog {
    let page = kept.read(cx);
    let project = &page.project.name;
    let catalog = Catalog { project, window, cx };
    match &form.page {
        Page::Browse(found) => {
            let pick = kept.clone();
            let input = mcp_catalog::search_field(&form.url.input)
                .off(form.stands.is_waiting() || page.oauth.checking.is_some());
            let dialog = catalog.browse(input, found, move |service, window, cx| {
                pick.update(cx, |page, cx| page.pick(service, window, cx));
            });
            if form.has_details() { dialog.child(fields(kept, form, window, cx)) } else { dialog }
        }
        Page::Connect { service, .. } if page.conflict(form, cx).is_none() => {
            let edit = kept.clone();
            catalog
                .connect(service, move |window, cx| edit.update(cx, |page, cx| page.edit_details(window, cx)))
                .child(note(page, form, window, cx))
        }
        Page::Details | Page::Connect { .. } => {
            let dialog = match form.had() {
                None => look::dialog("Add MCP server").lead(format!("Only agents in {project} will get these tools.")),
                Some(was) => {
                    look::dialog(format!("Edit {}", was.name)).lead(format!("Changes apply only to {project}."))
                }
            };
            dialog.width(DialogWidth::Wide).child(fields(kept, form, window, cx))
        }
    }
}

fn actions(kept: &Entity<Kept>, form: &Form, mut dialog: Dialog, cx: &App) -> Dialog {
    let page = kept.read(cx);
    if let Some(why) = form.stands.why_not() {
        dialog = dialog.child(problem("mcp-refused", why.to_owned()));
    }
    if page.has_oauth() && matches!(form.auth, AuthFields::SignIn) {
        let open = kept.clone();
        dialog = dialog.start(
            mcp_catalog::oauth_settings()
                .off(!page.can_review(cx))
                .on_click(move |_, window, cx| open.update(cx, |page, cx| page.inspect(false, window, cx))),
        );
        if page.oauth.checking.is_some() {
            dialog = dialog.child(waiting_line("Checking OAuth settings…", cx));
        }
    }
    let off = !page.can_go(cx);
    let retry = matches!(form.stands, FormStands::NotListed(_));
    if retry {
        let anyway = kept.clone();
        let label = if form.had().is_some() { "Save anyway" } else { "Add anyway" };
        dialog = dialog.start(
            look::button("mcp-anyway", ButtonKind::Borderless, ControlSize::Regular, label)
                .off(off)
                .on_click(move |_, window, cx| anyway.update(cx, |page, cx| page.go_anyway(window, cx))),
        );
    }
    let go = kept.clone();
    dialog.confirms(mcp_catalog::submit(form.does(cx), retry).off(off)).on_confirm(move |window, cx| {
        go.update(cx, |page, cx| page.go(window, cx));
        false
    })
}

fn fields(kept: &Entity<Kept>, form: &Form, window: &Window, cx: &App) -> impl gpui_kit::IntoElement + use<> {
    let page = kept.read(cx);
    let off = form.stands.is_waiting() || page.oauth.checking.is_some();
    let field = |label: &'static str, id: &'static str, field: &Field| {
        mcp_catalog::labelled(label, setting_field(label, id, &field.input).off(off))
    };
    let custom = matches!(form.page, Page::Browse(_));
    let name = if custom {
        mcp_catalog::custom_name(&form.name.input)
    } else {
        setting_field("Name", "mcp-name", &form.name.input)
    };
    let mut fields = mcp_catalog::fields(name.off(off));
    if let Some(name) = page.conflict(form, cx) {
        fields = fields.child(problem(
            "mcp-conflict",
            format!("{} already has a server called {name}. Choose another name for this account.", page.project.name),
        ));
    }
    let url = form.url.value(cx);
    if !custom {
        fields = fields.child(field("URL", "mcp-url", &form.url));
    }
    if ToolServerUrl::looks_keyed(&url) {
        fields = fields.child(
            look::banner(BannerKind::Warning).child(
                div()
                    .id("mcp-url-says")
                    .role(Role::Status)
                    .aria_label(words::LOOKS_KEYED)
                    .child(words::LOOKS_KEYED)
                    .test_support(),
            ),
        );
    }
    let choose = kept.clone();
    fields = fields.child(mcp_catalog::authentication(form.auth.way(), move |way, window, cx| {
        choose.update(cx, |page, cx| page.choose(way, window, cx));
    }));
    match &form.auth {
        AuthFields::Key { key, header } => {
            fields = fields.child(field("Key", "mcp-key", key)).child(field("Header", "mcp-header", header));
        }
        AuthFields::Neither | AuthFields::SignIn => {
            fields = fields.child(note(page, form, window, cx));
        }
    }
    if form.stands.asks(|| form.is_asked(cx)) {
        let said = tool_server_checks::asking(&url);
        fields = fields
            .child(waiting_line(said.clone(), cx).id("mcp-asking").role(Role::Status).aria_label(said).test_support());
    }
    fields.id("mcp-panel").test_support()
}

fn note(page: &Kept, form: &Form, window: &Window, cx: &App) -> impl gpui_kit::IntoElement + use<> {
    let says: SharedString = if form.does(cx) == Does::SignIn
        && let Some(current) = page.signing_in.read(cx).blocking()
    {
        current.why_wait(&page.records)
    } else if form.auth.way() == Way::Neither {
        "Roundhouse will connect without a key or sign-in.".into()
    } else if page.has_oauth()
        && let Some(server) = form.had()
        && let Some(app) = page.oauth.clients.iter().find(|app| app.servers.contains(&server.id))
    {
        format!(
            "{} uses {}, a {} OAuth client.",
            server.name,
            app.name,
            client_core::mcp_oauth::provider(&app.registration.issuer)
        )
        .into()
    } else if page.has_oauth() && !matches!(form.page, Page::Details) {
        PERMISSIONS.into()
    } else if page.has_oauth() && form.does(cx) == Does::SignIn {
        "Sign in checks whether you need to supply an OAuth client.".into()
    } else if let Some(edit) = form.edit(cx) {
        tool_server_edits::way_says(Way::SignIn, Some(&edit)).into()
    } else {
        "Your browser will open so you can choose an account.".into()
    };
    mcp_catalog::note(says, window, cx)
}
