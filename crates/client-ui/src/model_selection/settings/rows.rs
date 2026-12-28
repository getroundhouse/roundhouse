use std::sync::{Arc, LazyLock};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Div, Image, ImageFormat, Img, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};
use look::{BadgeKind, ButtonKind, ControlSize, IconSize, Lined as _, RowSize, Space};
use protocol::model::{AgentKind, Rev};
use protocol::model_scale::{ModelChoice, ScaleLevelId};
use protocol::prompt::ModelSelection;

use super::super::picker::{detail, grow};
use super::changes::reorder;
use super::page::{icon, label};
use super::{Assignment, Editor};

/// One row of a level.
#[derive(Clone, Copy)]
struct Line {
    row: usize,
    /// Where its choice is in the saved order.
    at: usize,
    /// Where a choice dropped on it goes in the saved order.
    place: usize,
    single: bool,
}

struct Dragged {
    level: ScaleLevelId,
    rev: Rev,
    from: usize,
    title: String,
}

impl Render for Dragged {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        look::over(cx).p(Space::Small).child(label(self.title.clone(), w))
    }
}

fn agent_icon(agent: AgentKind, w: &Window) -> Option<Img> {
    fn png(bytes: &[u8]) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
    }
    static CODEX: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/codex_dark.png")));
    static CLAUDE: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/claude-code.png")));
    static ANTIGRAVITY: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!("icons/antigravity.png")));
    let icon = match agent {
        AgentKind::Claude => &CLAUDE,
        AgentKind::Codex => &CODEX,
        AgentKind::Antigravity => &ANTIGRAVITY,
        AgentKind::Unknown => return None,
    };
    Some(img(Arc::clone(icon)).size(IconSize::Large.size(w)).flex_none())
}

impl Editor {
    fn effort_width(&self) -> Pixels {
        px(if self.narrow() { 88.0 } else { 112.0 })
    }

    fn agent_width(&self) -> Pixels {
        px(if self.narrow() { 124.0 } else { 144.0 })
    }

    pub(super) fn model_rows(&self, w: &Window, cx: &Context<Self>) -> Div {
        let at = self.at();
        let level = &self.prefs.levels[at];
        let shown = self.all.shown(level).collect::<Vec<_>>();
        let single = shown.len() == 1;
        let title = h_flex()
            .min_h(ControlSize::Regular.height(w))
            .gap(Space::Small)
            .when(!self.narrow(), |row| row.child(label(format!("Level {}", at + 1), w)).child(grow()))
            .child(
                look::button("add-model", ButtonKind::Outlined, ControlSize::Regular, "Add model…")
                    .icon(Glyph::Plus)
                    .off(self.saving())
                    .on_click(cx.listener(|t, _, w, cx| t.assign(Assignment::Add(t.at()), w, cx))),
            )
            .when(self.narrow(), |row| row.child(grow()))
            .child(self.level_menu(cx));
        let heading = h_flex()
            .h(RowSize::Small.height(w))
            .line_under(cx)
            .child(detail("Model", w, cx).flex_1().when(!single, |v| v.pl(Space::XXLarge)))
            .child(detail("Effort", w, cx).w(self.effort_width()))
            .child(detail("Agent", w, cx).w(self.agent_width()))
            .child(div().w(ControlSize::Small.height(w)));
        let rows = shown.iter().enumerate().map(|(row, &i)| {
            // The top row goes ahead of choices that aren’t shown too, so what someone makes the default stays the
            // default once another agent is connected.
            let place = if row == 0 { 0 } else { i };
            self.model_line(&level.choices[i], Line { row, at: i, place, single }, w, cx)
        });
        v_flex()
            .gap(Space::Large)
            .child(v_flex().gap(Space::XSmall).child(title).child(self.hint(w, cx)))
            .when(!shown.is_empty(), |v| v.child(v_flex().child(heading).children(rows)))
    }

    fn model_line(&self, c: &ModelChoice, line: Line, w: &Window, cx: &Context<Self>) -> impl IntoElement {
        let Line { row, at: from, place, single } = line;
        let colors = look::colors(cx);
        let grip = h_flex()
            .id(("model-grip", row))
            .pl(Space::XSmall)
            .w(Space::XXLarge)
            .cursor(gpui_kit::CursorStyle::OpenHand)
            .child(icon(Glyph::GripVertical, w).text_color(colors.text_muted))
            .on_drag(
                Dragged { level: self.selected, from, rev: self.prefs.rev, title: self.all.title(c) },
                |d, _, _, cx| cx.new(|_| Dragged { title: d.title.clone(), ..*d }),
            );
        let name = h_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Small)
            .child(label(self.all.model(c), w).min_w_0().truncate())
            .when(row == 0 && !single, |v| v.child(look::badge(BadgeKind::Plain, "Default")));
        let agent = h_flex()
            .w(self.agent_width())
            .gap(Space::Small)
            .text_color(colors.text_muted)
            .children(agent_icon(c.agent, w))
            .child(div().min_w_0().truncate().child(self.all.name(c.agent).to_owned()));
        let hover = colors.raised_hover;
        h_flex()
            .id(("saved-model", row))
            .h(RowSize::Large.height(w))
            .line_under(cx)
            .when(!single, |v| v.child(grip))
            .child(name)
            .child(div().w(self.effort_width()).truncate().child(self.all.effort(c).unwrap_or_else(|| "—".into())))
            .child(agent)
            .child(self.model_menu(row, cx))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(hover))
            .on_drop(cx.listener(move |t, d: &Dragged, _, cx| {
                if t.selected == d.level && t.prefs.rev == d.rev {
                    let at = t.at();
                    t.edit(cx, |p| reorder(&mut p.levels[at].choices, d.from, place));
                }
            }))
    }

    fn hint(&self, w: &Window, cx: &Context<Self>) -> Div {
        let at = self.at();
        let level = &self.prefs.levels[at];
        let n = at + 1;
        let first = self.all.default_at(level);
        let other = |p: &ModelSelection| first.filter(|c| !c.matches(p));
        let text = if first.is_none() {
            "Add a model to use this level.".into()
        } else if let Some(choices) = &self.preview.chat {
            match self.prefs.resolve(level.id, |a| choices.models(a)) {
                None => format!("No model at level {n} is available in this chat."),
                Some(p) => other(&p).map_or_else(
                    || self.usual_hint(),
                    |first| {
                        let (used, first) = (self.all.label(&p).title(), self.all.title(first));
                        format!("In this chat, level {n} would use {used} because {first} is unavailable.")
                    },
                ),
            }
        } else if let Some((name, choices)) = &self.preview.workspace {
            match self.prefs.resolve(level.id, |a| choices.models(a)) {
                None => format!("No model at level {n} is available on {name}."),
                Some(p) if other(&p).is_some() => {
                    format!("On {name}, new workspaces at level {n} would start with {}.", self.all.label(&p).title())
                }
                Some(_) => self.usual_hint(),
            }
        } else {
            self.usual_hint()
        };
        h_flex().min_h(ControlSize::Small.height(w)).child(detail(text, w, cx))
    }

    fn usual_hint(&self) -> String {
        if self.all.shown(&self.prefs.levels[self.at()]).count() == 1 {
            "Add another model to use it as an alternative.".into()
        } else {
            "Drag to reorder. Choosing this level selects the first available model.".into()
        }
    }
}
