use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Div, ParentElement as _, Styled as _, div, px};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Space};

use super::catalog::CatalogStudy;
use super::choices::{View, grow, select, small};
use super::picker::{Query, segments};
use super::window::ModelSettings as Layout;

impl View<'_> {
    pub(super) fn assign_model(&self, layout: Layout) -> Div {
        let moving = layout == Layout::Move;
        let study = if moving { CatalogStudy::Transfer } else { CatalogStudy::Medium };
        let (verb, note) = if moving {
            ("Move to 4", "Orion High will become the default at 6.")
        } else {
            ("Add to 4", "Sol High stays the default at 4.")
        };
        let header =
            h_flex().child(self.label("Add a model to level 4")).child(grow()).child(small("cancel", "Cancel"));
        let options = h_flex()
            .items_stretch()
            .gap(Space::Small)
            .h(RowSize::Small.height(self.window) * 8.0 + Space::XSmall.size() * 7.0)
            .child(self.model_matches(study))
            .child(self.effort_options(study).w(px(190.0)));
        let button = look::button("add", ButtonKind::Main, ControlSize::Regular, verb)
            .after(look::key(look::KeyKind::Plain, "enter"));
        v_flex()
            .gap(Space::Medium)
            .child(header)
            .child(Query { text: "opus", hint: "Search models, agents and efforts" })
            .child(options)
            .child(
                h_flex()
                    .gap(Space::Small)
                    .line_over(self.cx)
                    .pt(Space::Medium)
                    .child(self.detail(note).flex_1())
                    .child(button),
            )
    }

    pub(super) fn speeds(&self, layout: Layout) -> Div {
        let faster = layout == Layout::FasterOnly;
        let filter = if faster { "Faster only" } else { "All speeds" };
        let sol = if layout == Layout::Speed { "Standard" } else { "Fast" };
        let rows = [
            ("Sol", "Codex", sol, "Levels 3 and 4"),
            ("Sol Mini", "Codex", "Standard", "—"),
            ("Atlas", "Codex", "Standard", "—"),
            ("Haiku", "Claude Code", "Standard", "Level 1"),
            ("Sonnet", "Claude Code", "Standard", "Levels 2, 3 and 4"),
            ("Opus", "Claude Code", "Fast", "Levels 4 and 5"),
        ];
        let title = self.settings_title("Models", "Model speeds");
        let head = h_flex()
            .pb(Space::Small)
            .gap(Space::Medium)
            .line_under(self.cx)
            .child(self.detail("Model").w(px(146.0)))
            .child(self.detail("Agent").w(px(142.0)))
            .child(self.detail("On your scale").flex_1())
            .child(self.detail("Usual speed").w(px(206.0)));
        let lines = rows.into_iter().filter(|row| !faster || row.2 != "Standard").enumerate().map(
            |(i, (name, agent, speed, levels))| {
                let choices: &[_] =
                    if agent == "Codex" { &["Standard", "Fast", "Ultra fast"] } else { &["Standard", "Fast"] };
                let mut control = look::switch(look::SwitchKind::Tracked);
                for &s in choices {
                    control = control.words(format!("{i}-{s}"), s, s == speed, |_, _| {});
                }
                h_flex()
                    .line_under(self.cx)
                    .gap(Space::Medium)
                    .h(RowSize::Large.height(self.window))
                    .child(self.label(name).w(px(146.0)))
                    .child(div().w(px(142.0)).child(agent))
                    .child(self.detail(levels).flex_1())
                    .child(h_flex().w(px(206.0)).child(control))
            },
        );
        v_flex()
            .gap(Space::XLarge)
            .child(title)
            .child(self.setting_copy(
                "Usual speed at every effort",
                "Faster speeds may use more of your allowance. You can still change speed in the composer.",
            ))
            .child(
                h_flex()
                    .gap(Space::Medium)
                    .child(grow().child(Query { text: "", hint: "Search models and agents" }))
                    .child(segments(&["All speeds", "Faster only"], filter)),
            )
            .child(v_flex().child(head).children(lines))
            .child(self.detail("Only models with a choice of speeds appear here. Existing chats keep their speed."))
    }

    pub(super) fn change_length(&self, removing: bool) -> Div {
        let (title, label, kind) = if removing {
            ("Remove level 4", "Remove level", ButtonKind::Removes)
        } else {
            ("Add a level", "Add level", ButtonKind::Main)
        };
        let (start, text) = if removing {
            ("Choose a level…", "Choose a new starting level before removing level 4.")
        } else {
            ("Level 5  ·  Sol High", "Keep following the same level as it moves from 4 to 5.")
        };
        let form = v_flex().gap(Space::XLarge).child(self.settings_title("Models", title));
        let form = if removing {
            form.child(self.setting_copy(
                "Four choices will leave the scale",
                "Sol High, Opus High, Sonnet Extra high and Gemini Pro Medium will still appear in Models.",
            ))
        } else {
            form.child(
                h_flex()
                    .gap(Space::XLarge)
                    .child(v_flex().gap(Space::Small).child(self.label("Position")).child(select(
                        "position",
                        "Before level 4",
                        206.0,
                    )))
                    .child(v_flex().gap(Space::Small).child(self.label("Default model")).child(select(
                        "new",
                        "Opus Medium  ·  Claude Code",
                        264.0,
                    ))),
            )
        };
        form.child(self.renumbered(removing))
            .child(
                h_flex()
                    .justify_between()
                    .child(self.setting_copy("New workspaces", text))
                    .child(select("start", start, 206.0)),
            )
            .child(
                h_flex()
                    .line_over(self.cx)
                    .pt(Space::XLarge)
                    .gap(Space::Medium)
                    .child(self.detail("Existing chats and queued prompts keep their models."))
                    .child(grow())
                    .child(small("cancel", "Cancel"))
                    .child(look::button("change", kind, ControlSize::Regular, label).off(removing)),
            )
    }

    fn renumbered(&self, removing: bool) -> Div {
        let old = ["Sol High", "Opus Max"];
        let new: &[_] = if removing { &["Opus Max"] } else { &["Opus Medium", "Sol High", "Opus Max"] };
        let head = h_flex()
            .line_under(self.cx)
            .pb(Space::Small)
            .gap(Space::Medium)
            .child(self.detail("Level").w(px(84.0)))
            .child(self.detail("Now").w(px(280.0)))
            .child(self.detail("After this change"));
        let lines = (0..old.len().max(new.len())).map(|i| {
            h_flex()
                .line_under(self.cx)
                .gap(Space::Medium)
                .h(RowSize::Large.height(self.window))
                .child(h_flex().w(px(84.0)).child(self.number(i + 4, false)))
                .child(self.detail(*old.get(i).unwrap_or(&"—")).w(px(280.0)))
                .child(self.label(*new.get(i).unwrap_or(&"—")))
        });
        v_flex().child(head).children(lines)
    }
}
