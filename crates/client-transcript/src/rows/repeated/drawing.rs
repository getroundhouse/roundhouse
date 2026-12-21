use ::transcript::calls::{self, typed};
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement, SharedString, Styled, TestSupportExt as _, Window, div,
};
use look::{ChipKind, ChipSize, LineText, Size, Space};
use protocol::capability::calls::{Call, CallKind};

use super::super::expansion;
use super::super::line::{call_title, lead, opening, still_icon};
use super::super::tools::{self, Toggle};
use super::Member;
use crate::folds::Fold;

pub(crate) struct Header {
    pub(crate) icon: IconName,
    pub(crate) name: SharedString,
    pub(crate) server: Option<SharedString>,
    pub(crate) count: usize,
}

impl Header {
    fn new(call: &Call, kind: CallKind, server: Option<SharedString>, count: usize) -> Self {
        // Individual calls can use a description or an action specific to their input.
        let usual = |icon| (icon, typed::title(call));
        let (icon, name) = match kind {
            CallKind::Mcp => (IconName::Plug, calls::tool_name(&typed::title(call))),
            CallKind::Other => (tools::typed::ICON, calls::tool_name(&typed::title(call))),
            CallKind::Command => (tools::command::ICON, calls::UNDESCRIBED.into()),
            CallKind::Read | CallKind::ViewImage => (IconName::FileText, "Read".into()),
            CallKind::Write => usual(IconName::FilePlus),
            CallKind::Edit => usual(IconName::FilePen),
            CallKind::Patch => usual(IconName::Files),
            CallKind::NotebookEdit => (IconName::NotebookPen, "Edit a notebook".into()),
            CallKind::Search => (IconName::Search, "Search".into()),
            CallKind::FindFiles => usual(IconName::Search),
            CallKind::Fetch | CallKind::WebSearch => usual(IconName::Globe),
            CallKind::Subagent | CallKind::MessageSubagent | CallKind::StopSubagent => usual(tools::agent::ICON),
            CallKind::WaitForSubagents => (tools::agent::ICON, "Wait for subagents".into()),
            CallKind::GenerateImage => usual(IconName::ImagePlus),
            CallKind::Advisor => usual(IconName::Lightbulb),
            CallKind::WriteInput => (tools::typed::ICON, "Interact with a command".into()),
            CallKind::Lsp => (tools::typed::ICON, "Language server".into()),
            CallKind::FindInPage
            | CallKind::Todos
            | CallKind::Skill
            | CallKind::Sleep
            | CallKind::Monitor
            | CallKind::Schedule
            | CallKind::Workflow
            | CallKind::Questions
            | CallKind::Plan
            | CallKind::Unknown => usual(tools::typed::ICON),
        };
        Self { icon, name: name.into(), server, count }
    }

    pub(crate) fn draw(
        self,
        id: ElementId,
        open: bool,
        toggle: impl Fn(&mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Self { icon, name, server, count } = self;
        let label = match &server {
            Some(server) => format!("{name}, {server}, {count} calls"),
            None => format!("{name}, {count} calls"),
        };
        let count = format!("×{count}");
        let text = LineText::new(window, cx);
        let tool = h_flex()
            .min_w_0()
            .gap(Space::Small)
            .child(call_title(name, server.is_some(), &text))
            .children(server.map(|name| look::chip(ChipKind::Server, ChipSize::Regular, name).gives_way()));
        let icon = still_icon(if open { IconName::ChevronDown } else { icon }, window, cx);
        opening(id, label.into(), open, toggle, window, cx)
            .child(lead(icon, Size::Inline.width(window), open, window, cx))
            .child(tool)
            .child(text.detail.set(div().flex_none().text_color(look::colors(cx).text_muted).child(count)))
            .test_support()
            .into_any_element()
    }
}

impl Member {
    pub(in crate::rows) fn header(
        &self,
        call: &Call,
        server: Option<SharedString>,
        open: bool,
        toggle: &Toggle,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        if self.index != 0 {
            return None;
        }
        let key = self.key().clone();
        let id = key.element("calls");
        let this = toggle.shared.this.clone();
        let seq = toggle.seq;
        let clicked = move |cx: &mut App| {
            let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Calls, !open, cx));
        };
        Some(Header::new(call, self.group.kind, server, self.group.count).draw(id, open, clicked, window, cx))
    }

    pub(in crate::rows) fn child(&self, call: AnyElement, window: &Window, cx: &App) -> Div {
        expansion::segment(self.index == 0, self.last(), window, cx).child(call)
    }

    pub(in crate::rows) fn last(&self) -> bool {
        self.index + 1 == self.group.count
    }
}
