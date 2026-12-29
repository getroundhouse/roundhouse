//! What an agent asks to change in Roundhouse's settings. The hub supplies all of it but the new value and the reason.
use ::transcript::calls::diff;
use client_ui::Approval;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::capability::approvals::{AfterDenial, Decision, Remember, SettingsChange};
use protocol::client::reader::Body;
use protocol::model::{ApprovalId, Seq, aws_trust};

use super::around::Around;
use super::{ChangeAsked, Shared, empty, row};

pub(crate) fn settings_change(body: &Body) -> Option<SettingsChange> {
    let Body::ApprovalRequested { approval_id, request, .. } = body else { return None };
    SettingsChange::read(approval_id, request)
}

/// For the line that takes someone back to the request.
pub(crate) fn named(change: &SettingsChange) -> &'static str {
    match change {
        SettingsChange::Image { .. } => "Change image script",
        SettingsChange::Aws { .. } => "Set AWS role",
        SettingsChange::PublicAddress { .. } => "Turn on public address",
    }
}

pub(super) fn card(
    seq: Seq,
    (body, change): (&Body, SettingsChange),
    around: &Around,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Body::ApprovalRequested { approval_id, request, .. } = body else { return empty() };
    if !around.approval_open() {
        let asked = match change {
            SettingsChange::Image { project, provider, .. } => format!("Image script for {project} on {provider}"),
            SettingsChange::Aws { project, .. } => format!("AWS role for {project}"),
            SettingsChange::PublicAddress { hub } => format!("Public address for {hub}"),
        };
        return row().child(muted(asked, cx)).into_any_element();
    }
    let who = around.agent.as_deref().unwrap_or("the agent");
    let Setting { icon, question, owner, details, value, effect, verb, page } = setting(change, window, cx);
    let note = format!("You can change it in {page}.");
    let approval = Approval {
        icon,
        question,
        target: owner.fields().into_iter().chain(details).collect(),
        reason: Some((format!("Why {who} is asking").into(), request.why.clone().unwrap_or_default().into())),
        input: value,
        effect: Some(effect),
        controls: controls(shared, approval_id, seq, (note, verb), window, cx),
    };
    row().child(approval).into_any_element()
}

/// All that's particular to one setting's card. The rest is the same for each, and only the reason is in the agent's
/// words.
struct Setting {
    icon: IconName,
    question: SharedString,
    owner: Owner,
    details: Vec<(&'static str, SharedString)>,
    /// The new value, unless the question says it.
    value: Option<Div>,
    /// What happens if the person approves.
    effect: SharedString,
    verb: &'static str,
    /// Where in Settings a person changes it.
    page: &'static str,
}

enum Owner {
    Project(String),
    Hub(String),
}

impl Owner {
    fn fields(self) -> Vec<(&'static str, SharedString)> {
        match self {
            Self::Project(name) => vec![("Project", name.into())],
            Self::Hub(name) => vec![("Hub", name.into()), ("Shared by", "Every project".into())],
        }
    }
}

fn setting(change: SettingsChange, window: &Window, cx: &App) -> Setting {
    match change {
        SettingsChange::Image { project, provider, current, before, after, .. } => Setting {
            icon: IconName::FilePen,
            question: if after.is_empty() {
                "Remove the image script and rebuild?".into()
            } else {
                "Save this script and rebuild the base image?".into()
            },
            owner: Owner::Project(project),
            details: vec![("Machine provider", provider.into())],
            value: Some(script(&before, &after, window, cx)),
            effect: if current {
                "Roundhouse saves this script and starts a rebuild. New workspaces use the current image until the build succeeds."
            } else {
                "Roundhouse saves this script and starts a build. New workspaces on this provider wait for a successful build."
            }
            .into(),
            verb: "Save and rebuild",
            page: "Machines",
        },
        SettingsChange::Aws { hub, project, before, after } => Setting {
            icon: IconName::Cloud,
            question: format!("Set the AWS role for {project}?").into(),
            details: vec![
                ("AWS account", aws_trust::account(&after).unwrap_or_default().to_owned().into()),
                ("Region", after.region.as_str().to_owned().into()),
            ],
            value: Some({
                let was = before.map(|role| {
                    if role.region == after.region { role.arn } else { format!("{} in {}", role.arn, role.region.as_str()) }
                });
                replacing("IAM role", after.arn, was, window, cx)
            }),
            effect: format!(
                "Every agent in {project} can use the role, except on Local while it’s set to use {hub}’s AWS login.\nRoundhouse can’t see what the role allows. Its policies are in IAM."
            )
            .into(),
            owner: Owner::Project(project),
            verb: "Set role",
            page: "Credentials",
        },
        SettingsChange::PublicAddress { hub } => Setting {
            icon: IconName::Globe,
            question: "Turn on this hub’s public address?".into(),
            owner: Owner::Hub(hub),
            details: Vec::new(),
            value: None,
            effect: "Your hub gets a public HTTPS address through Roundhouse Link. Traffic is end-to-end encrypted.\nPublic certificate logs list the address.".into(),
            verb: "Turn on",
            page: "Roundhouse Link",
        },
    }
}

/// A value in place of the one there is, if there is one.
fn replacing(name: &'static str, after: String, before: Option<String>, window: &Window, cx: &App) -> Div {
    let value = |name, value: String| {
        let value = div().typeset_code(window, cx).child(value);
        v_flex().gap(Space::XSmall).child(label(name, window, cx)).child(value)
    };
    v_flex().gap(Space::Medium).child(value(name, after)).children(before.map(|before| value("Instead of", before)))
}

fn script(before: &str, after: &str, window: &Window, cx: &App) -> Div {
    let change = ChangeAsked::one("image.sh", vec![diff::from_text(before, after)]);
    v_flex().gap(Space::Small).child(label("Changes to the image script", window, cx)).children(change.rows(window, cx))
}

fn label(name: &'static str, window: &Window, cx: &App) -> Div {
    muted(name, cx).typeset(Type::Detail, window).emphasis()
}

fn muted(words: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(look::colors(cx).text_muted).child(words.into())
}

fn controls(
    shared: &Shared,
    approval: &ApprovalId,
    seq: Seq,
    (note, verb): (String, &'static str),
    window: &Window,
    cx: &App,
) -> Div {
    let button = |id: &'static str, text: &'static str, kind, decision: Decision| {
        let (this, approval) = (shared.this.clone(), approval.clone());
        look::button(ElementId::NamedInteger(id.into(), seq.get()), kind, ControlSize::Regular, text).on_click(
            move |_, _, cx| {
                let _ = this.update(cx, |t, cx| t.answer_approval(approval.clone(), decision.clone(), cx));
            },
        )
    };
    let deny = Decision::Deny { words: None, then: AfterDenial::Continue, keep: None };
    h_flex()
        .gap(Space::Small)
        .child(muted(note, cx).flex_1().min_w_0().typeset(Type::Detail, window))
        .child(button("decline-change", "Deny", ButtonKind::Outlined, deny))
        .child(button("approve-change", verb, ButtonKind::Main, Decision::Allow { remember: Remember::Once }))
}
