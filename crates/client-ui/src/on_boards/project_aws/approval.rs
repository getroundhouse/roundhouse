use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, Space, Type, Typeset as _};

use super::parts::{ADDRESS, ROLE, button, muted};
use crate::on_boards::Approval;

#[derive(Clone, Copy)]
pub enum AwsRequest {
    Address,
    Role,
}

pub fn aws_approval(request: AwsRequest) -> Undecided {
    Undecided::new(move |window, cx| {
        match request {
            AwsRequest::Address => Approval {
                icon: Lucide::Globe,
                question: "Turn on this hub’s public address?",
                target: &[("Hub", "This Mac"), ("Shared by", "Every project")],
                reason: Some((
                    "Why Claude is asking",
                    "AWS reads the hub’s public keys there. It has to be on before I create the identity provider.",
                )),
                input: value("Address", ADDRESS, window, cx),
                effect: Some(
                    "Your hub gets a public HTTPS address through Roundhouse Link. Traffic is end-to-end encrypted.\nPublic certificate logs list the address.",
                ),
                controls: controls("Turn it off in Roundhouse Link.", "Turn on", window, cx),
            },
            AwsRequest::Role => Approval {
                icon: Lucide::Cloud,
                question: "Set the AWS role for roundhouse?",
                target: &[("Project", "roundhouse"), ("AWS account", "111122223333"), ("Region", "us-west-2")],
                reason: Some((
                    "Why Claude is asking",
                    "It’s the role I added in infra/agents.tf. It can read CloudWatch logs and the staging S3 buckets.",
                )),
                input: value("IAM role", ROLE, window, cx),
                effect: Some(
                    "Every agent in roundhouse can use the role, except on Local, which uses This Mac’s AWS login.\nRoundhouse can’t see what the role allows. Its policies are in IAM.",
                ),
                controls: controls("Agents must ask again to change it.", "Set role", window, cx),
            },
        }
        .into_any_element()
    })
}

fn value(label: &'static str, value: &'static str, window: &Window, cx: &App) -> Div {
    v_flex()
        .gap(Space::XSmall)
        .child(muted(label, cx).typeset(Type::Detail, window).emphasis())
        .child(div().typeset_code(window, cx).child(value))
}

fn controls(note: &'static str, verb: &'static str, window: &Window, cx: &App) -> Div {
    h_flex()
        .gap(Space::Small)
        .child(muted(note, cx).flex_1().typeset(Type::Detail, window))
        .child(button("deny", ButtonKind::Outlined, "Deny"))
        .child(button("allow", ButtonKind::Main, verb))
}
