use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _, div, px};
use look::{BadgeKind, ButtonKind, ControlSize, Lined as _, RowSize, Side, Space, Type, Typeset as _};

use super::choices::{Choice, EXTENDED, OTHER, SCALE, USUAL, View, grow, small};
use super::scale::others;
use super::window::ModelSettings as Layout;

impl Layout {
    fn promoted_opus(self) -> bool {
        matches!(self, Self::Applied | Self::Updated | Self::Saved | Self::Restore)
    }

    fn starting_level(self) -> usize {
        if self == Self::Crowded { 3 } else { 4 }
    }

    fn custom(self) -> bool {
        self.promoted_opus() || matches!(self, Self::Reordered | Self::Crowded | Self::Add | Self::Move)
    }

    pub(super) fn levels(self) -> &'static [Choice] {
        if matches!(self, Self::Crowded | Self::Add | Self::Move) { &EXTENDED } else { &SCALE }
    }

    pub(super) fn available(self, choice: Choice) -> bool {
        self != Self::Unavailable || choice != USUAL
    }

    fn first_available(self, level: Choice) -> Option<Choice> {
        self.choices(level).into_iter().find(|&choice| self.available(choice))
    }

    pub(super) fn choices(self, level: Choice) -> Vec<Choice> {
        let mut items = vec![level];
        if self == Self::Solo {
            return items;
        }
        if self.levels() == EXTENDED {
            items.extend(others(level));
        } else if level == USUAL {
            items.push(OTHER);
            items.extend(others(level).take(2));
            if self.promoted_opus() {
                items.swap(0, 1);
            } else if self == Self::Reordered {
                items.swap(1, 2);
            }
        } else if level.level == Some(3) {
            items.extend(others(level).take(1));
        }
        items
    }
}

impl View<'_> {
    pub(super) fn settings(&self, layout: Layout) -> Div {
        let narrow = matches!(layout, Layout::Narrow | Layout::NarrowLevel);
        let pane = v_flex()
            .w(px(if narrow { 504.0 } else { 880.0 }))
            .p(Space::XXLarge)
            .bg(look::colors(self.cx).pane)
            .gap(Space::XLarge);
        let editor = match layout {
            Layout::Speed | Layout::SpeedFast | Layout::FasterOnly => return pane.child(self.speeds(layout)),
            Layout::Insert => return pane.child(self.change_length(false)),
            Layout::Remove => return pane.child(self.change_length(true)),
            Layout::NarrowLevel => {
                return pane.child(self.settings_title("Models", "Level 4")).child(self.model_rows(layout));
            }
            Layout::Narrow => self.level_list(layout),
            Layout::Add | Layout::Move => self.side_by_side(layout, self.assign_model(layout)),
            Layout::StartRow
            | Layout::StartRowMenu
            | Layout::ModelMenu
            | Layout::Reordered
            | Layout::Unavailable
            | Layout::Saved
            | Layout::Updated
            | Layout::Restore
            | Layout::Applied
            | Layout::Crowded
            | Layout::Solo
            | Layout::Organize => self.side_by_side(layout, self.model_rows(layout)),
        };
        pane.relative()
            .child(self.settings_title("Agents", "Models"))
            .child(self.level_header(layout).pb(Space::Large).line_under(self.cx))
            .child(
                v_flex()
                    .relative()
                    .gap(Space::XLarge)
                    .child(editor)
                    .child(self.speed_link(narrow))
                    .when(layout == Layout::StartRowMenu, |v| v.child(self.start_menu(layout))),
            )
            .when(layout == Layout::Restore, |v| v.child(self.confirm_reset()))
    }

    pub(super) fn settings_title(&self, back: &'static str, name: &'static str) -> Div {
        h_flex()
            .gap(Space::Small)
            .child(small("back", back).stands_out(&[Side::Left]).after(self.icon(Glyph::ChevronRight)))
            .child(div().typeset(Type::PageTitle, self.window).child(name))
    }

    pub(super) fn setting_copy(&self, name: &'static str, explanation: &'static str) -> Div {
        v_flex().gap(Space::XSmall).child(self.label(name)).child(self.detail(explanation))
    }

    fn level_list(&self, layout: Layout) -> Div {
        let label = "New workspaces";
        let number = layout.starting_level();
        let level = layout.levels()[number - 1];
        let model = layout.first_available(level).map_or_else(|| "Unavailable".to_owned(), Choice::title);
        let value = format!("Level {number}  ·  {model}");
        let description = format!("{label}, {value}");
        let c = look::colors(self.cx);
        let content = h_flex()
            .gap(Space::Small)
            .flex_1()
            .min_w_0()
            .child(self.icon(Glyph::Settings2).text_color(c.text_muted))
            .child(v_flex().flex_1().min_w_0().gap(Space::XSmall).child(self.label(label)).child(self.detail(value)))
            .child(self.icon(Glyph::ChevronDown).text_color(c.text_muted));
        let row = look::list_row("start", RowSize::Large)
            .button(description)
            .wraps()
            .chosen(layout == Layout::StartRowMenu)
            .child(content);
        v_flex().gap(Space::Large).child(row).child(self.level_index(layout))
    }

    fn start_menu(&self, layout: Layout) -> Div {
        let height = RowSize::Large.height(self.window) + Space::XLarge.size();
        let panel = look::over(self.cx).absolute().left_0().top(height + Space::XSmall.size());
        let rows = layout.levels().iter().enumerate().map(|(i, &level)| {
            let chosen = i + 1 == layout.starting_level();
            let current = layout.first_available(level);
            look::list_row(("start", i), RowSize::Regular)
                .chosen(chosen)
                .child(self.number(i + 1, chosen))
                .child(self.label(current.map_or_else(|| "Unavailable".to_owned(), Choice::title)).flex_1())
                .children(current.map(|choice| self.detail(choice.agent)))
        });
        let menu =
            v_flex().gap(Space::XSmall).child(self.heading().child(self.detail("Starting level"))).children(rows);
        panel.w(px(246.0)).p(look::ROWS_INSET).child(menu)
    }

    fn level_header(&self, layout: Layout) -> Div {
        let custom = layout.custom();
        let source = if custom { "Custom" } else { "Roundhouse" };
        let title = h_flex()
            .gap(Space::Small)
            .child(self.label("Intelligence levels"))
            .child(look::badge(BadgeKind::Plain, source));
        let help = h_flex().gap(Space::Small).h(ControlSize::Regular.height(self.window));
        let controls = if custom {
            help.child(self.detail("You manage this scale.")).child(
                look::button("restore", ButtonKind::Borderless, ControlSize::Small, "Use Roundhouse levels…")
                    .on(layout == Layout::Restore),
            )
        } else {
            help.child(self.detail("Edit a level to make a custom copy and stop automatic updates."))
        };
        v_flex().gap(Space::XSmall).child(title).child(controls)
    }

    fn confirm_reset(&self) -> Div {
        let actions = h_flex()
            .justify_end()
            .gap(Space::Small)
            .child(look::button("cancel", ButtonKind::Edged, ControlSize::Regular, "Cancel"))
            .child(look::button("reset", ButtonKind::Removes, ControlSize::Regular, "Replace levels"));
        let confirmation =
            v_flex()
                .gap(Space::Medium)
                .child(self.label("Replace your custom levels?"))
                .child("Roundhouse will manage your levels again. Your custom scale will be discarded.")
                .child(self.detail(
                    "New workspaces will start at 4 with Sol High. Existing chats and model speeds stay the same.",
                ))
                .child(actions);
        look::over(self.cx).absolute().left(px(169.0)).top(px(152.0)).w(px(380.0)).p(Space::Large).child(confirmation)
    }

    fn speed_link(&self, narrow: bool) -> Div {
        let detail = if narrow {
            "Set a speed for each model and agent."
        } else {
            "Set a speed for each model and agent. It applies at every effort."
        };
        h_flex()
            .line_over(self.cx)
            .pt(Space::XLarge)
            .child(self.setting_copy("Model speeds", detail))
            .child(grow())
            .child(
                look::button("speeds", ButtonKind::Quiet, ControlSize::Regular, "Manage speeds")
                    .after(self.icon(Glyph::ChevronRight))
                    .stands_out(&[Side::Right]),
            )
    }

    fn side_by_side(&self, layout: Layout, pane: Div) -> Div {
        h_flex()
            .items_stretch()
            .gap(Space::XLarge)
            .child(self.level_list(layout).w(px(226.0)).pr(Space::Large).line_right(self.cx))
            .child(pane.flex_1().min_w_0())
    }
}
