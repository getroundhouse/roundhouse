//! A connection test temporarily takes the place of the provider's live status.
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize};
use protocol::model::ProviderStatus;

use super::provider_rows;
use crate::waiting_line::waiting_line;

#[derive(Default, Clone)]
pub(in super::super) enum Feedback {
    #[default]
    Idle,
    Working,
    Error(String),
    Testing,
    Passed,
    TestFailed(String),
}

impl Feedback {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Working | Self::Testing)
    }

    pub(super) fn message(&self, cx: &App) -> Option<Div> {
        match self {
            Self::Working => Some(div().text_color(look::colors(cx).text_muted).child("Working…")),
            Self::Error(error) => {
                Some(div().child(look::banner(look::BannerKind::Error).id("provider-error").child(error.clone())))
            }
            Self::Idle | Self::Testing | Self::Passed | Self::TestFailed(_) => None,
        }
    }

    pub(super) fn status(&self, status: ProviderStatus) -> &'static str {
        match self {
            Self::Testing => "Testing…",
            Self::Passed => "Test passed",
            Self::TestFailed(_) => "Test failed",
            Self::Idle | Self::Working | Self::Error(_) => provider_rows::connection(status),
        }
    }

    pub(in super::super) fn connection(&self, status: ProviderStatus, window: &Window, cx: &App) -> AnyElement {
        let label = self.status(status);
        let id = match self {
            Self::Testing => "provider-testing",
            Self::Passed => "provider-test-passed",
            Self::TestFailed(error) => return failure(error.clone(), cx),
            Self::Idle | Self::Working | Self::Error(_) => "provider-status",
        };
        let line = if matches!(self, Self::Testing) {
            waiting_line(label, cx)
        } else {
            provider_rows::status(label, window, cx)
        };
        line.id(id).role(Role::Status).aria_label(label).test_support().into_any_element()
    }
}

fn failure(error: String, cx: &App) -> AnyElement {
    look::button("provider-test-failed", ButtonKind::Quiet, ControlSize::Regular, "Test failed")
        .icon(Icon::new(Lucide::TriangleAlert).text_color(look::colors(cx).warning))
        .stands_out(&[look::Side::Right])
        .tooltip("Show connection error")
        .on_click(move |_, window, cx| {
            let error = error.clone();
            look::open_dialog(window, cx, move |_, _| {
                look::dialog("Connection test failed").lead(error.clone()).closes(look::button(
                    "close-test-error",
                    ButtonKind::Quiet,
                    ControlSize::Large,
                    "Close",
                ))
            });
        })
        .into_any_element()
}
