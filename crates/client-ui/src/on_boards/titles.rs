use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{BarKind, BarSize, ButtonKind, ControlSize, Lined as _, Signal, Size, Space, TabWidth, Type, Typeset as _};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleTiming {
    FirstPrompt,
    KeepUpToDate,
}

#[derive(IntoElement)]
pub struct TitleSettings {
    general: Div,
}

pub fn title_settings() -> TitleSettings {
    TitleSettings { general: div().col_start(1).row_start(1) }
}

impl ParentElement for TitleSettings {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.general.extend(children);
    }
}

impl RenderOnce for TitleSettings {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The last setting ends at (322, 319) inside the gallery window's two-point edge.
        let next = div().col_start(1).row_start(1).pl(px(324.0)).pt(px(321.0));
        div()
            .grid()
            .grid_cols(1)
            .grid_rows(1)
            .child(self.general)
            .child(next.child(div().w(px(880.0)).child(title_setting(TitleTiming::FirstPrompt))))
    }
}

pub fn title_setting(timing: TitleTiming) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = look::colors(cx);
        let description = match timing {
            TitleTiming::FirstPrompt => "Name each workspace and chat from its first prompt.",
            TitleTiming::KeepUpToDate => "Update workspace and chat titles as the work changes.",
        };
        let choices = look::switch(look::SwitchKind::Tracked)
            .words("first-prompt", "First prompt only", timing == TitleTiming::FirstPrompt, |_, _| {})
            .words("keep-up-to-date", "Keep up to date", timing == TitleTiming::KeepUpToDate, |_, _| {});
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(div().emphasis().child("Automatic titles"))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(description));
        h_flex()
            .w_full()
            .gap(Space::Large)
            .py(Space::Large)
            .line_under(cx)
            .typeset(Type::Body, window)
            .text_color(colors.text)
            .child(words)
            .child(div().flex_none().child(choices))
            .into_any_element()
    })
}

pub fn title_tabs(first: &'static str, second: Option<&'static str>) -> Undecided {
    Undecided::new(move |_, cx| {
        let tab = |id: &'static str, title: &'static str, showing| {
            look::tab(id, title, TabWidth::Even)
                .mark(look::chat_mark(Signal::Idle, Size::Inline, cx))
                .showing(showing)
                .closes(look::icon_button(
                    format!("close-{id}"),
                    ButtonKind::Borderless,
                    ControlSize::Small,
                    IconName::Close,
                ))
        };
        let tabs = h_flex()
            .h_full()
            .child(tab("first", first, second.is_none()))
            .children(second.map(|title| tab("second", title, true)));
        look::bar(BarKind::Tabs, BarSize::Regular)
            .child(tabs)
            .child(look::icon_button("new-tab", ButtonKind::Borderless, ControlSize::Regular, IconName::Plus))
            .into_any_element()
    })
}
