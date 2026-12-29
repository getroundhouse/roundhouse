use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Space};

use super::parts::{button, muted};

/// Where a project's AWS tab offers an agent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AwsAgent {
    /// The project has no role.
    SetUp,
    /// Someone is entering a role, so Save is the main button.
    SetUpInstead,
    /// AWS refused the role.
    Fix,
}

pub fn aws_agent(offer: AwsAgent) -> Undecided {
    Undecided::new(move |window, cx| {
        let beside = match offer {
            AwsAgent::SetUp => button("setup", ButtonKind::Main, "Set up with an agent"),
            AwsAgent::SetUpInstead => button("setup", ButtonKind::Outlined, "Set up with an agent"),
            AwsAgent::Fix => button("test", ButtonKind::Outlined, "Test connection"),
        };
        let words = muted("Agents assume an IAM role, with no static credentials.", cx).flex_1().min_w_0();
        let refusal = (offer == AwsAgent::Fix).then(|| {
            let why = "AWS refused this role. Its account needs an identity provider for this hub’s public address, \
                       with sts.amazonaws.com as an audience.";
            let icon = Icon::new(Lucide::TriangleAlert).sized(IconSize::Regular, window).flex_none();
            let icon = h_flex().h(ControlSize::Small.height(window)).child(icon.text_color(look::colors(cx).warning));
            let why = h_flex().items_start().gap(Space::Small).child(icon).child(div().flex_1().min_w_0().child(why));
            h_flex().gap(Space::Large).child(why.flex_1().min_w_0()).child(button(
                "fix",
                ButtonKind::Main,
                "Fix with an agent",
            ))
        });
        v_flex()
            .w_full()
            .gap(Space::Small)
            .child(h_flex().gap(Space::Large).child(words).child(beside))
            .children(refusal)
            .into_any_element()
    })
}
