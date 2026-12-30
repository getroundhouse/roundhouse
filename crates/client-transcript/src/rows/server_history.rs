//! What the person decided, independently of how the subsequent call ended.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{IconSize, IconSizing as _, Space, Type, Typeset as _};
use protocol::capability::approvals::Decision;
use protocol::capability::asking::{Field, FieldKind, ServerAnswer, ServerRequest, ServerWants};
use protocol::client::reader::Item;
use serde_json::Value;

use super::around::Around;
use super::{Shared, block, line, row};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::texts::{Draws, TextAt, Written};
use crate::transcript::ServerMark;

pub(super) fn draw(
    request: &ServerRequest,
    item: &Item,
    around: &Around,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let seq = item.order.id.seq;
    let key = ItemKey::Event(seq, 0);
    let answer = match item.approval.as_ref().map(|reply| reply.decision.as_deref()) {
        Some(Some(Decision::Respond(answer))) => Some(answer),
        Some(None) => None,
        _ => Some(&ServerAnswer::Unknown),
    };
    // A later run can use the same name for another connection.
    let mark = ServerMark::named(request.server.as_str());
    let history = History { request, answer, open: around.open };
    let id = key.element("server-history");
    let body = history.open.then(|| {
        let written = Written::unfound(TextAt::only(seq, 0), key.element("server-message"), &request.message);
        shared.texts.draw(&shared.selection, &written, Draws::Server)
    });
    let this = shared.this.clone();
    let open = history.open;
    let toggle = move |cx: &mut App| {
        let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Output, !open, cx));
    };
    row()
        .child(history.line(id, mark, toggle, window, cx))
        .children(body.map(|message| history.details(message, window, cx)))
        .into_any_element()
}

pub(crate) struct History<'a> {
    pub(crate) request: &'a ServerRequest,
    pub(crate) answer: Option<&'a ServerAnswer>,
    pub(crate) open: bool,
}

impl History<'_> {
    fn outcome(&self) -> &'static str {
        match self.answer {
            Some(ServerAnswer::Accept { .. }) => {
                if matches!(&self.request.wants, ServerWants::Form { fields } if fields.is_empty()) {
                    "Confirmed"
                } else {
                    "Submitted"
                }
            }
            Some(ServerAnswer::Decline) => "Declined",
            Some(ServerAnswer::Cancel) => "Canceled",
            Some(ServerAnswer::Unknown) => "Requested",
            None => "Expired",
        }
    }

    pub(crate) fn line(
        &self,
        id: ElementId,
        mark: ServerMark,
        toggle: impl Fn(&mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let arrow = if self.open { IconName::ChevronDown } else { IconName::ChevronRight };
        let muted = look::colors(cx).text_muted;
        let (title, status) = (mark.title(), self.outcome());
        let label = format!("{title}, {status}");
        let text = h_flex()
            .flex_wrap()
            .flex_1()
            .min_w_0()
            .gap_x(Space::Small)
            .child(div().child(title))
            .child(div().text_color(muted).child(status));
        line::opening(id, label.into(), self.open, toggle, window, cx)
            .h_auto()
            .whitespace_normal()
            .typeset(Type::Body, window)
            .child(mark)
            .child(text)
            .child(Icon::new(arrow).sized(IconSize::Regular, window).text_color(muted))
            .test_support()
            .into_any_element()
    }

    pub(crate) fn details(&self, message: AnyElement, window: &Window, cx: &App) -> Div {
        let mut body = v_flex().gap(Space::Medium).p(Space::Medium).typeset(Type::Body, window).child(message);
        if let Some(ServerAnswer::Accept { values }) = self.answer
            && let ServerWants::Form { fields } = &self.request.wants
        {
            if !values.is_empty() {
                body = body.child(look::line());
            }
            for (index, field) in fields.iter().enumerate() {
                let Some(value) = values.get(&field.key) else { continue };
                let label = &field.title;
                let key = div().text_color(look::colors(cx).text_muted).child(label.clone());
                let answer = display(field, value);
                let line = h_flex()
                    .items_start()
                    .gap(Space::Small)
                    .id(("server-answer", index))
                    .role(Role::Label)
                    .aria_label(format!("{label}, {answer}"))
                    .child(key)
                    .child(div().flex_1().min_w_0().child(answer))
                    .test_support();
                body = body.child(line);
            }
        }
        block::frame(cx).child(body)
    }
}

fn display(field: &Field, value: &Value) -> String {
    match value {
        Value::String(text) => match &field.kind {
            FieldKind::Choice { options, .. } => options
                .iter()
                .find(|option| option.value == *text)
                .map_or_else(|| text.clone(), |option| option.label.clone()),
            FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::YesOrNo { .. } | FieldKind::Unknown => {
                text.clone()
            }
        },
        Value::Bool(yes) => if *yes { "Yes" } else { "No" }.into(),
        Value::Array(items) => items.iter().map(|item| display(field, item)).collect::<Vec<_>>().join(", "),
        Value::Number(_) | Value::Null | Value::Object(_) => value.to_string(),
    }
}
