use client_core::tool_server_checks;
use client_core::tool_server_edits::{self, Way};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use super::super::field::{FIELDS_WIDTH, Field, Says, captioned, setting_field};
use super::super::panel::{self, Closes, Framed, button, buttons};
use super::form::{AuthFields, Form, Of};
use super::going::FormStands;
use super::kept::{Kept, Panel, Shows};
use super::{Drawing, sign_in_panel, words};
use crate::waiting_line::waiting_line;

const PAGE: &str = "mcp";

const AUTHENTICATION: &str = "Authentication";

/// As wide as the header's field under it, so their ends line up.
const WAY_WIDTH: Pixels = px(200.0);

/// Room for a way and its note.
const WAYS_WIDTH: Pixels = px(320.0);

pub(super) fn draw(drawing: &Drawing<'_>, open: &Panel, window: &Window, cx: &App) -> AnyElement {
    let framed = match &open.shows {
        Shows::Form(form) => self::form(drawing, form, window, cx),
        Shows::SigningIn => match drawing.kept.read(cx).signing_in.read(cx).under_way() {
            Some(under_way) => sign_in_panel::sign_in(drawing, under_way, cx),
            // It has just gone, and the panel goes with it before the next frame.
            None => return div().into_any_element(),
        },
    };
    let (kept, scroll) = (drawing.kept.clone(), drawing.scroll.clone());
    let laid_out = move |bounds, window: &mut Window, cx: &mut App| {
        kept.update(cx, |kept, _| kept.laid_out(bounds, &scroll, window));
    };
    panel::framed(PAGE, &open.place, framed, laid_out, drawing.open_panel, window, cx)
}

fn form(drawing: &Drawing<'_>, form: &Form, window: &Window, cx: &App) -> Framed {
    let (url, edit, chosen) = (form.url.value(cx), form.edit(cx), form.auth.way());
    let had = match &form.of {
        Of::New(_) => None,
        Of::Had(was) => Some(&**was),
    };
    let there = drawing.records.tool_server_at(&url, had.map(|was| &was.id)).map(|server| &server.name);
    // Nothing in it changes what was sent while the hub saves it.
    let off = form.stands.is_waiting();
    let key = match &form.auth {
        AuthFields::Key { header, key } => {
            Some(key_row(header, key, tool_server_edits::key_says(edit.as_ref()), off, window, cx))
        }
        AuthFields::SignIn | AuthFields::Neither => None,
    };
    let asking = form.stands.asks(|| form.is_asked(cx)).then(|| self::asking(&url, cx));
    let way = h_flex().child(ways(drawing, chosen, off));
    let fields = v_flex()
        .gap(look::Space::Large)
        .child(labelled("Name", "mcp-name", &form.name, words::name_says(there), off, window, cx))
        .child(labelled("URL", "mcp-url", &form.url, words::url_says(&url, there), off, window, cx))
        .child(captioned(
            AUTHENTICATION,
            "mcp-way",
            way,
            tool_server_edits::way_says(chosen, edit.as_ref()),
            window,
            cx,
        ))
        .children(key)
        .children(asking);
    let (title, lead) = match had {
        None => ("Add an MCP server".into(), words::ADD),
        Some(was) => (words::edit_title(&was.name).into(), words::EDIT),
    };
    let closes = Closes::new(drawing.act(Kept::put_away_panel));
    Framed {
        title,
        lead: lead.into(),
        body: Some(fields.into_any_element()),
        refused: form.stands.why_not().map(str::to_string),
        buttons: form_buttons(drawing, form, &closes, cx),
        closes,
    }
}

fn asking(url: &str, cx: &App) -> AnyElement {
    let said = SharedString::from(tool_server_checks::asking(url));
    let line = waiting_line(said.clone(), cx);
    line.id("mcp-asking").role(Role::Status).aria_label(said).test_support().into_any_element()
}

fn form_buttons(drawing: &Drawing<'_>, form: &Form, closes: &Closes, cx: &App) -> Div {
    let off = !drawing.kept.read(cx).can_go(cx);
    let does = words::does(form.does(cx));
    let (anyway, goes) = match &form.stands {
        FormStands::NotListed(_) => {
            let anyway = button("mcp-anyway", words::anyway(does), false, off, drawing.act(Kept::go_anyway));
            (Some(anyway), words::TRY_AGAIN)
        }
        FormStands::Open | FormStands::Saving { .. } | FormStands::Refused(_) => (None, does),
    };
    let cancel = closes.button("mcp-cancel", "Cancel", false);
    buttons().child(cancel).children(anyway).child(button("mcp-panel-go", goes, true, off, drawing.act(Kept::go)))
}

fn ways(drawing: &Drawing<'_>, chosen: Way, off: bool) -> look::MenuButton {
    let kept = drawing.kept.clone();
    look::button("mcp-way", look::ButtonKind::Outlined, look::ControlSize::Regular, words::way_called(chosen))
        .accessibility_label(format!("{AUTHENTICATION}: {}", words::way_called(chosen)))
        .width(WAY_WIDTH)
        .off(off)
        .menu(Anchor::TopLeft, move |menu: look::Menu, _, _| {
            Way::ALL.into_iter().fold(menu.width(WAYS_WIDTH), |menu, way| {
                let kept = kept.clone();
                let row = look::menu_row(words::way_called(way)).note(words::way_note(way), look::NoteKind::Detail);
                menu.row(row.chosen(way == chosen).on_choose(move |window, cx| {
                    kept.update(cx, |kept, cx| kept.choose(way, window, cx));
                }))
            })
        })
}

fn key_row(header: &Field, key: &Field, key_says: &'static str, off: bool, window: &Window, cx: &App) -> Div {
    let header = labelled("Header", "mcp-header", header, words::HEADER_SAYS, off, window, cx);
    let key = labelled("Key", "mcp-key", key, key_says, off, window, cx);
    h_flex()
        .items_start()
        .w_full()
        .max_w(FIELDS_WIDTH)
        .gap(look::Space::Large)
        .child(div().flex_none().w(WAY_WIDTH).child(header))
        .child(div().flex_1().min_w_0().child(key))
}

fn labelled(
    called: &'static str,
    id: &'static str,
    field: &Field,
    says: impl Into<Says>,
    off: bool,
    window: &Window,
    cx: &App,
) -> Div {
    captioned(called, id, setting_field(called, id, &field.input).off(off), says, window, cx)
}
