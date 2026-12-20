use std::sync::{Arc, LazyLock};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, Image, ImageFormat, Img, ParentElement as _, Pixels, Styled as _, div, img, px};
use look::{BadgeKind, ButtonKind, ControlSize, IconSize, Lined as _, RowSize, Space};

use super::choices::{Choice, USUAL, View, action, grow, small};
use super::window::ModelSettings as Layout;

impl Layout {
    fn effort_width(self) -> Pixels {
        px(if self == Self::NarrowLevel { 88.0 } else { 112.0 })
    }

    fn agent_width(self) -> Pixels {
        px(if self == Self::NarrowLevel { 124.0 } else { 144.0 })
    }
}

impl View<'_> {
    fn agent_icon(&self, agent: &str) -> Option<Img> {
        fn png(bytes: &[u8]) -> Arc<Image> {
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
        }
        static CODEX: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/codex_dark.png")));
        static CLAUDE: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/claude-code.png")));
        static ANTIGRAVITY: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/antigravity.png")));
        let icon = match agent {
            "Codex" => &CODEX,
            "Claude Code" => &CLAUDE,
            "Antigravity" => &ANTIGRAVITY,
            _ => return None,
        };
        Some(img(Arc::clone(icon)).size(IconSize::Large.size(self.window)).flex_none())
    }

    pub(super) fn level_index(&self, layout: Layout) -> Div {
        let list = layout.levels().iter().enumerate().map(|(i, &level)| {
            let choices = layout.choices(level);
            let current = choices[0];
            let selected = level == USUAL && layout != Layout::Narrow;
            look::list_row(("level", i), RowSize::Large)
                .chosen(selected)
                .child(self.number(i + 1, selected))
                .child(self.label(current.model))
                .child(self.detail(current.effort))
                .child(grow())
                .when(choices.len() > 1, |v| v.child(self.detail(format!("+{}", choices.len() - 1))))
                .when(layout == Layout::Narrow, |v| v.child(self.icon(Glyph::ChevronRight)))
        });
        v_flex()
            .gap(Space::XSmall)
            .child(self.heading().child(self.detail("Level defaults")))
            .children(list)
            .when(layout.levels().len() < 7, |v| {
                v.child(h_flex().pt(Space::Small).child(small("more-levels", "Add level…").icon(Glyph::Plus)))
            })
    }

    fn edit_title(&self, layout: Layout) -> Div {
        let compact = layout == Layout::NarrowLevel;
        let mut row = h_flex().h(ControlSize::Regular.height(self.window)).gap(Space::Small);
        if !compact {
            row = row.child(self.label("Level 4")).child(grow());
        }
        row.child(look::button("add", ButtonKind::Outlined, ControlSize::Regular, "Add model…").icon(Glyph::Plus))
            .when(compact, |v| v.child(grow()))
            .child(action("manage-level", Glyph::Ellipsis).on(layout == Layout::Organize).tooltip("Level actions"))
    }

    pub(super) fn model_rows(&self, layout: Layout) -> Div {
        let choices = layout.choices(USUAL);
        let single = choices.len() == 1;
        let heading = h_flex()
            .h(RowSize::Small.height(self.window))
            .line_under(self.cx)
            .child(self.detail("Model").flex_1().when(!single, |v| v.pl(Space::XXLarge)))
            .child(self.detail("Effort").w(layout.effort_width()))
            .child(self.detail("Agent").w(layout.agent_width()))
            .child(div().w(ControlSize::Small.height(self.window)));
        v_flex()
            .relative()
            .gap(Space::Large)
            .child(v_flex().gap(Space::XSmall).child(self.edit_title(layout)).child(self.level_hint(layout)))
            .child(
                v_flex()
                    .child(heading)
                    .children(choices.iter().enumerate().map(|(i, &value)| self.model_line(value, i, layout))),
            )
            .when(layout == Layout::Organize, |v| v.child(self.organize_menu()))
            .when(layout == Layout::ModelMenu, |v| v.child(self.model_menu()))
    }

    fn model_line(&self, choice: Choice, i: usize, layout: Layout) -> Div {
        let single = layout == Layout::Solo;
        let c = look::colors(self.cx);
        let grip =
            h_flex().pl(Space::XSmall).w(Space::XXLarge).child(self.icon(Glyph::GripVertical).text_color(c.text_muted));
        h_flex()
            .h(RowSize::Large.height(self.window))
            .line_under(self.cx)
            .when(!single, |v| v.child(grip))
            .when(!layout.available(choice), |v| v.text_color(c.text_muted))
            .child(
                h_flex()
                    .flex_1()
                    .gap(Space::Small)
                    .child(self.label(choice.model))
                    .when(i == 0 && !single, |v| v.child(look::badge(BadgeKind::Plain, "Default"))),
            )
            .child(div().w(layout.effort_width()).child(choice.effort))
            .child(
                h_flex()
                    .w(layout.agent_width())
                    .gap(Space::Small)
                    .text_color(c.text_muted)
                    .children(self.agent_icon(choice.agent))
                    .child(choice.agent),
            )
            .child(
                look::icon_button(("choice", i), ButtonKind::Quiet, ControlSize::Small, Glyph::Ellipsis)
                    .on(layout == Layout::ModelMenu && i == 1)
                    .tooltip("Model actions"),
            )
    }

    fn level_hint(&self, layout: Layout) -> Div {
        let offer_update = layout == Layout::Applied;
        let text = if offer_update {
            "Opus High is now the default."
        } else if layout == Layout::Updated {
            "Applied to 6 chats."
        } else if layout == Layout::Solo {
            "Add another model to use it as an alternative at 4."
        } else if layout == Layout::Unavailable {
            "Sol High is unavailable. Level 4 will use Opus High."
        } else {
            "Drag to reorder. Roundhouse uses the first available model."
        };
        h_flex()
            .h(ControlSize::Small.height(self.window))
            .gap(Space::Small)
            .child(self.detail(text))
            .when(offer_update, |v| {
                v.child(look::button("apply-chats", ButtonKind::Borderless, ControlSize::Small, "Apply to 6 chats").tooltip(
                    "Use Opus High in all 6 chats that took the old default at 4. Queued prompts keep their models.",
                ))
            })
    }

    fn model_menu(&self) -> Div {
        let row = |id, name: &'static str| look::list_row(id, RowSize::Small).child(name);
        let top = ControlSize::Regular.height(self.window)
            + Space::XSmall.size()
            + ControlSize::Small.height(self.window)
            + Space::Large.size()
            + RowSize::Small.height(self.window)
            + RowSize::Large.height(self.window) * 2.0;
        look::over(self.cx).w(px(182.0)).p(look::ROWS_INSET).absolute().top(top).right_0().child(
            v_flex()
                .gap(Space::XSmall)
                .child(row("default", "Make default"))
                .child(row("lower", "Move down"))
                .child(look::line())
                .child(row("edit", "Edit model…"))
                .child(row("move", "Move to level…"))
                .child(row("remove-model", "Remove from level")),
        )
    }

    fn organize_menu(&self) -> Div {
        let row = |id, name: &'static str| look::list_row(id, RowSize::Small).child(name);
        look::over(self.cx)
            .w(px(202.0))
            .p(look::ROWS_INSET)
            .absolute()
            .top(ControlSize::Regular.height(self.window) + Space::XSmall.size())
            .right_0()
            .child(
                v_flex()
                    .gap(Space::XSmall)
                    .child(row("insert", "Insert level above…"))
                    .child(row("insert-after", "Insert level below…"))
                    .child(look::line())
                    .child(row("move-up", "Move to level 3"))
                    .child(row("move-down", "Move to level 5"))
                    .child(look::line())
                    .child(row("remove", "Remove level 4…")),
            )
    }
}
