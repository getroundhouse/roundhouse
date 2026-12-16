//! The hub supplies the target, the old script and the effect. The agent supplies only the new script and its reason.
use client_core::Given;
use client_core::calls::EditFile;
use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::capability::approvals::{AfterDenial, Asks, Decision, Remember};
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use protocol::model::Seq;

use super::{ChangeAsked, Shared, empty, row};

pub(crate) fn image_request(body: &EventBody) -> bool {
    let EventBody::ApprovalRequested { approval_id, request, .. } = body else { return false };
    approval_id.is_project_change()
        && matches!(&request.asks, Asks::Call { call: Call::Mcp { server, tool, .. } }
            if server.as_str() == "roundhouse" && tool == "update_project")
}

pub(super) fn card(seq: Seq, body: &EventBody, open: bool, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    let EventBody::ApprovalRequested { approval_id, request, .. } = body else { return empty() };
    let Asks::Call { call: Call::Mcp { input, .. } } = &request.asks else { return empty() };
    let value = |key: &str| input[key].as_str().unwrap_or_default();
    if !open {
        return row()
            .child(div().text_color(look::colors(cx).text_muted).child(format!(
                "Image script for {} on {}",
                value("project"),
                value("provider")
            )))
            .into_any_element();
    }
    let label =
        |name: &'static str| div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(name);
    let target = [("Project", "project"), ("Machine provider", "provider"), ("Hub", "hub")]
        .map(|(name, key)| v_flex().flex_1().gap(Space::XSmall).child(label(name)).child(value(key).to_owned()));
    let given = Given::Edit(EditFile { path: "image.sh", edits: vec![(value("before"), value("after"))] });
    let Some(change) = ChangeAsked::of(&given) else { return empty() };
    let effect = if input["current"].as_bool() == Some(true) {
        "Roundhouse saves this script and starts a rebuild. New workspaces use the current image until the build succeeds."
    } else {
        "Roundhouse saves this script and starts a build. New workspaces on this provider wait for a successful build."
    };
    let body = v_flex()
        .gap(Space::Medium)
        .child(h_flex().gap(Space::XLarge).children(target))
        .child(look::line())
        .child(
            v_flex()
                .gap(Space::XSmall)
                .child(label("Why the agent is asking"))
                .child(request.why.clone().unwrap_or_default()),
        )
        .child(v_flex().gap(Space::Small).child(label("Changes to the image script")).children(change.rows(window, cx)))
        .child(v_flex().gap(Space::XSmall).child(label("If you approve")).child(effect));
    let controls = actions(shared, approval_id, seq);
    let title = if value("after").is_empty() {
        "Remove the image script and rebuild?"
    } else {
        "Save this script and rebuild the base image?"
    };
    row()
        .child(TranscriptCard {
            icon: IconName::FilePen,
            title: title.into(),
            body,
            response: Response::Waiting(controls),
        })
        .into_any_element()
}

fn actions(shared: &Shared, approval_id: &protocol::model::ApprovalId, seq: Seq) -> gpui_kit::Div {
    let button = |id: &'static str, text: &'static str, kind, decision: Decision| {
        let (this, approval) = (shared.this.clone(), approval_id.clone());
        look::button(ElementId::NamedInteger(id.into(), seq.get()), kind, ControlSize::Regular, text).on_click(
            move |_, _, cx| {
                let _ = this.update(cx, |t, cx| t.answer_approval(approval.clone(), decision.clone(), cx));
            },
        )
    };
    h_flex()
        .justify_end()
        .gap(Space::Small)
        .child(button(
            "decline-image",
            "Deny",
            ButtonKind::Quiet,
            Decision::Deny { words: None, then: AfterDenial::Continue, keep: None },
        ))
        .child(button(
            "approve-image",
            "Save and rebuild",
            ButtonKind::Main,
            Decision::Allow { remember: Remember::Once },
        ))
}
