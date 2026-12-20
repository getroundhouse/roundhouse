use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, TestSupportExt as _, Window,
    div,
};
use look::{Lined as _, Space, Type, Typeset as _};

use super::files::{counts, detail, parts};
use super::screen::Changes;
use crate::chrome;

#[derive(Clone, Copy)]
enum Step {
    File,
    Edit,
}

impl Changes {
    pub(super) fn reading(&self, screen: Div, window: &Window, cx: &Context<Self>) -> Div {
        let (Some(reader), Some((index, at))) = (&self.reader, self.position(cx)) else { return screen };
        let file = &self.listing.files[index];
        let (path, name) = parts(file);
        let title = v_flex()
            .flex_1()
            .min_w_0()
            .child(div().typeset(Type::Heading, window).truncate().child(name.to_owned()))
            .when(!path.is_empty(), |title| title.child(detail(path.to_string(), window, cx)));
        let head = h_flex()
            .flex_none()
            .px(Space::Large)
            .py(Space::Small)
            .gap(Space::Small)
            .line_under(cx)
            .child(title)
            .child(counts(file));
        let selected = reader.read(cx);
        let edits = selected.targets.len();
        // Reserve half the bar even while the file loads so repeated taps reach the same arrow.
        let edit = h_flex().flex_1().min_w_0().when(edits > 1, |group| {
            group
                .child(steps(Step::Edit, selected.edit, edits, window, cx))
                .child(div().h(Type::Body.default_lines(window)).child(look::line().down()))
        });
        let bottom = crate::safe_area::insets(window, cx).effective().bottom;
        let footer = h_flex()
            .flex_none()
            .bg(look::colors(cx).inset)
            .line_over(cx)
            .px(Space::Small)
            .pt(Space::Small)
            .pb(bottom + Space::Small.size())
            .child(edit)
            .child(steps(Step::File, at, self.listing.matches.len(), window, cx));
        screen.child(head).child(div().flex_1().min_h_0().overflow_hidden().child(reader.clone())).child(footer)
    }

    fn move_to(&mut self, step: Step, to: usize, cx: &mut Context<Self>) {
        match step {
            Step::File => {
                if let Some(&index) = self.listing.matches.get(to) {
                    self.select(index, cx);
                }
            }
            Step::Edit => {
                if let Some(reader) = &self.reader {
                    reader.update(cx, |reader, cx| reader.jump(to, cx));
                }
            }
        }
    }
}

fn steps(step: Step, at: usize, count: usize, window: &Window, cx: &Context<Changes>) -> Div {
    let (word, left, right, previous, next) = match step {
        Step::File => ("File", IconName::ChevronLeft, IconName::ChevronRight, "Previous file", "Next file"),
        Step::Edit => ("Edit", IconName::ArrowUp, IconName::ArrowDown, "Previous edit", "Next edit"),
    };
    let arrow = |name: &'static str, icon, to: Option<usize>| {
        chrome::icon_button(SharedString::from(name), icon, name).off(to.is_none()).on_click(cx.listener(
            move |view, _, _, cx| {
                if let Some(to) = to {
                    view.move_to(step, to, cx);
                }
            },
        ))
    };
    let text = SharedString::from(format!("{word} {} of {count}", at + 1));
    let label = div()
        .id(text.clone())
        .test_support()
        .flex_1()
        .min_w_0()
        .text_center()
        .typeset(Type::Detail, window)
        .emphasis()
        .truncate()
        .child(text);
    let previous = arrow(previous, left, at.checked_sub(1));
    let next = arrow(next, right, (at + 1 < count).then_some(at + 1));
    h_flex().flex_1().min_w_0().child(previous).child(label).child(next)
}
