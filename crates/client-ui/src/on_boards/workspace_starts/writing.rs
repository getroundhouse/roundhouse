use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Corner, Shaped as _, Space};

use super::window::StartView;
use crate::model_selection::{Control, EmptyControl, SelectionLabel, Target};
use crate::workspace_start::{self as start, Destination};
use crate::{Composer, PromptLayout};

pub(super) const PROMPT: &str = "Keep the PR badge visible when the sidebar is narrow.";

impl StartView {
    pub(super) fn destination(self) -> Destination {
        let (project, repository, provider) = if self == Self::Narrow {
            ("Roundhouse infrastructure", "workspace-provisioning", "Build Studio")
        } else {
            ("roundhouse", "desktop", "Local")
        };
        let mut destination = Destination::new(start::project(project).with_caret());
        if self != Self::Simple {
            destination = destination
                .repository(start::repository(repository).with_caret())
                .provider(start::provider(provider).with_caret());
        }
        if matches!(self, Self::Blank | Self::Narrow | Self::Simple) {
            destination = destination.empty(start::create_empty());
        }
        destination
    }

    pub(super) fn composer(self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let shell = v_flex()
            .w_full()
            .border(look::EDGE)
            .border_color(colors.control_edge)
            .bg(colors.inset)
            .corners(Corner::Card);
        let (words, placeholder) = match self {
            Self::Blank | Self::Narrow | Self::Simple | Self::Files => ("What do you want to work on?", true),
            Self::Written | Self::Refused | Self::Unsent => (PROMPT, false),
            Self::Setup => ("Also check the archived rows.", false),
            Self::Transfer | Self::Empty | Self::Lifting | Self::Creating => ("Ask the agent to do something", true),
        };
        let line = h_flex()
            .text_color(if placeholder { colors.text_faint } else { colors.text })
            .when(!placeholder, |line| line.child(words))
            .child(div().h(px(18.0)).w(look::EDGE).bg(colors.brand))
            .when(placeholder, |line| line.child(words));
        let shell = shell.when(self == Self::Files, |shell| {
            shell.child(
                h_flex()
                    .px(Space::Medium)
                    .pt(Space::Medium)
                    .gap(Space::Small)
                    .child(
                        look::chip(look::ChipKind::File, look::ChipSize::Regular, "layout.log")
                            .on_remove("remove-layout", |_, _, _| {}),
                    )
                    .child(
                        look::chip(look::ChipKind::File, look::ChipSize::Regular, "sidebar.rs")
                            .on_remove("remove-sidebar", |_, _, _| {}),
                    ),
            )
        });
        let input = div().pt(Space::Large).px(Space::Large).child(line);
        let send = !placeholder || self == Self::Files;
        Composer::new(input, toolbar(send, window, cx)).new_prompt(shell, PromptLayout::Chat, None::<&str>, window, cx)
    }
}

fn toolbar(sendable: bool, window: &Window, cx: &App) -> Div {
    let icon = |id, glyph| look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, glyph);
    let picker = Control {
        target: Target::Chat,
        label: Some(SelectionLabel { number: Some(4), model: "Sol".into(), effort: Some("High".into()), speed: None }),
        available: vec![true; 5],
        open: false,
        preview: false,
        empty: EmptyControl::Choose,
    };
    let send = look::icon_button("send", ButtonKind::Main, ControlSize::Small, Glyph::ArrowUp).off(!sendable);
    h_flex()
        .px(Space::Medium)
        .pb(Space::Medium)
        .pt(Space::Small)
        .gap(Space::Small)
        .child(icon("add", Glyph::Plus))
        .child(picker.draw(window, cx, |_, _, _| {}, |_, _| {}))
        .child(div().flex_1())
        .child(icon("voice", Glyph::AudioLines))
        .child(icon("dictate", Glyph::Mic))
        .child(send)
}
