//! The same plan in its chat and partway through reading it in a workspace tab.

use client_ui::on_boards::RequestCard;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use image_view::{Drawing, Ground, Picture};
use look::on_boards::Undecided;
use look::{
    BarKind, BarSize, ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, Lined as _, RowSize, Shaped as _,
    Space, TabWidth, Type, Typeset as _,
};

use crate::diagrams::{self, Palette};

pub(super) const TITLE: &str = "Fix the Linux image build";
const CHAT: &str = "Linux sandbox";
const LEAD: &str =
    "Install the missing compiler and check both repositories before switching new workspaces to the rebuilt image.";
const SECTIONS: [&str; 8] = [
    "Overview",
    "What broke",
    "Build environment",
    "Image script",
    "Build checks",
    "Image rollout",
    "Recovery",
    "Test cases",
];
const CHECKS: usize = 4;

pub(super) fn request(window: &Window, cx: &App) -> look::Card {
    let colors = look::colors(cx);
    let heading = h_flex()
        .gap(Space::Small)
        .child(RequestCard::icon(Lucide::NotebookPen, window))
        .child(div().typeset(Type::Heading, window).child(TITLE));
    let review = look::button("review-plan", ButtonKind::Outlined, ControlSize::Regular, "Review plan")
        .icon(Lucide::ArrowUpRight);
    let scope =
        div().typeset(Type::Detail, window).text_color(colors.text_muted).child(format!("{} sections", SECTIONS.len()));
    look::on_boards::transcript_card()
        .child(heading)
        .child(div().text_color(colors.text_muted).child(LEAD))
        .child(h_flex().justify_between().child(scope).child(review))
}

pub fn plan_tab() -> Undecided {
    Undecided::new(|window, cx| {
        let document = pages(window, cx);
        let colors = look::colors(cx);
        let mark = || Icon::new(Lucide::NotebookPen).sized(IconSize::Large, window);
        let plan = look::tab("plan-tab", TITLE, TabWidth::Even).mark(mark()).replaced().showing(true);
        let chat = look::tab("chat-tab", CHAT, TabWidth::Even).mark(look::chat_mark(
            look::Signal::Idle,
            look::Size::Inline,
            cx,
        ));
        let tabs = look::bar(BarKind::Tabs, BarSize::Regular)
            .child(h_flex().h_full().child(plan).child(chat))
            .child(look::icon_button("add", ButtonKind::Borderless, ControlSize::Regular, Lucide::Plus));
        let band = look::bar(BarKind::Words, BarSize::Regular)
            .child(mark().text_color(colors.text_faint))
            .child(div().text_color(colors.text_muted).child(CHAT))
            .child(div().text_color(colors.text_faint).child("/"))
            .child(div().emphasis().child(TITLE))
            .end(look::icon_button("find", ButtonKind::Borderless, ControlSize::Regular, Lucide::Search));
        let column = v_flex().flex_1().h_full().min_w_0().px(Space::XLarge).child(document).child(decision(window, cx));
        v_flex()
            .w_full()
            .h(px(760.0))
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(tabs)
            .child(band)
            .child(h_flex().flex_1().min_h_0().child(outline(window, cx)).child(column))
            .into_any_element()
    })
}

fn outline(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let headings = SECTIONS.iter().enumerate().map(|(index, &title)| {
        let here = index == CHECKS;
        let label = div().text_color(if here { colors.text } else { colors.text_muted }).child(title);
        look::list_row(("heading", index), RowSize::Regular).chosen(here).child(label)
    });
    v_flex()
        .flex_none()
        .w(px(220.0))
        .h_full()
        .line_right(cx)
        .p(Space::Medium)
        .gap(Space::XSmall)
        .child(
            div()
                .px(Space::Small)
                .py(Space::Small)
                .typeset(Type::Detail, window)
                .text_color(colors.text_muted)
                .child("Outline"),
        )
        .children(headings)
}

fn pages(window: &mut Window, cx: &mut App) -> Div {
    let diagram = route(window, cx);
    let colors = look::colors(cx);
    let commands = v_flex()
        .p(Space::Medium)
        .gap(Space::XSmall)
        .corners(Corner::Control)
        .bg(colors.inset)
        .typeset_code(window, cx)
        .child("protoc --version")
        .child("(cd roundhouse && cargo build --locked)")
        .child("(cd signals && cargo build --locked)");
    let heading = |text: &'static str| div().typeset(Type::Heading, window).child(text);
    let body = v_flex()
        .flex_none()
        .w_full()
        .pt(Space::XLarge)
        .gap(Space::Large)
        .child(div().typeset(Type::PageTitle, window).child(SECTIONS[CHECKS]))
        .child("Start from a clean image. Check that the compiler is on the path, then build each repository from its own lockfile. Run these checks from the parent folder.")
        .child(commands)
        .child(heading(SECTIONS[CHECKS + 1]))
        .child("Keep the last successful image available while the new one builds. Only switch once both repositories pass.")
        .child(diagram)
        .child(heading(SECTIONS[CHECKS + 2]))
        .child("Save the build log and report the first failing command. Leave existing workspaces alone.")
        .child(heading(SECTIONS[CHECKS + 3]))
        .child("Try the build without protoc, then restore it and check that a new workspace can build both repositories.");
    v_flex().flex_1().min_h_0().overflow_hidden().child(body)
}

fn route(window: &mut Window, cx: &mut App) -> Div {
    const FLOW: &str = "flowchart LR\n  A[Build image] --> B{Check builds}\n  B --> C[Both pass] --> D[Use new image]\n  B --> E[Either fails] --> F[Keep old image]";
    let diagram = window.use_keyed_state("image-rollout", cx, |_, cx| {
        diagrams::svg(FLOW, &Palette::of(cx)).ok().and_then(|svg| Drawing::parse(&svg, Ground::Pane, cx.svg_renderer()))
    });
    let drawing = diagram.read(cx).clone();
    let Some(drawing) = drawing else { return div().child(FLOW) };
    let size = drawing.size();
    h_flex().justify_center().child(Picture::Drawing(drawing).framed(size, 1.0, cx))
}

fn decision(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let effect = v_flex().flex_1().child(div().emphasis().child("Approving returns Claude to full access.")).child(
        div()
            .typeset(Type::Detail, window)
            .text_color(colors.text_muted)
            .child("Changing the project’s image script still needs your approval."),
    );
    h_flex()
        .flex_none()
        .line_over(cx)
        .py(Space::Large)
        .gap(Space::Small)
        .child(effect)
        .child(look::button("revise", ButtonKind::Outlined, ControlSize::Regular, "Keep planning"))
        .child(look::on_boards::main_action(look::button(
            "approve",
            ButtonKind::Main,
            ControlSize::Regular,
            "Approve plan",
        )))
}
