use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, Context, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Space, SwitchKind};
use protocol::capability::settings::Speed;
use protocol::model::{AgentKind, ModelName};

use super::super::choices::speed_name;
use super::super::picker::{detail, grow};
use super::Editor;
use super::changes::speed;
use super::page::{copy, label};

pub(super) struct Row {
    pub agent: AgentKind,
    pub model: ModelName,
    pub name: String,
    pub speeds: Vec<(Speed, String)>,
    pub current: Speed,
    levels: String,
}

impl Editor {
    pub(super) fn speed_rows(&self, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let terms = query.to_lowercase();
        for source in &self.all.agents {
            let agent = source.kind;
            let Some(models) = self.all.models(agent) else { continue };
            let offered = models.offered.iter().map(|o| &o.model);
            let missing = self
                .prefs
                .speeds
                .iter()
                .filter(|s| s.agent == agent && models.offer(&s.model).is_none())
                .map(|s| &s.model);
            for model in offered.chain(missing) {
                let current = self.prefs.usual_speed(agent, model);
                if self.faster && current.is_standard() {
                    continue;
                }
                let name = crate::model_label(model, Some(models));
                let words = format!("{name} {} {}", source.name, model.as_str()).to_lowercase();
                if !terms.split_whitespace().all(|term| words.contains(term)) {
                    continue;
                }
                let offer = models.offer(model);
                let speeds = tiers(offer, current);
                if speeds.is_empty() {
                    continue;
                }
                let indexes = self
                    .prefs
                    .levels
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.choices.iter().any(|c| c.agent == agent && c.model == *model))
                    .map(|(i, _)| (i + 1).to_string())
                    .collect::<Vec<_>>();
                let levels = match indexes.len() {
                    0 => "—".into(),
                    1 => format!("Level {}", indexes[0]),
                    _ => format!("Levels {}", indexes.join(", ")),
                };
                rows.push(Row { agent, model: model.clone(), name, speeds, current: current.clone(), levels });
            }
        }
        rows
    }

    pub(super) fn speeds(&self, w: &Window, cx: &Context<Self>) -> Div {
        let search = look::field("search-speeds", &self.speed_filter, look::FieldKind::Boxed, ControlSize::Regular)
            .icon(gpui_kit::component::IconName::Search)
            .accessibility_label("Search models and agents");
        let mut filter = look::switch(SwitchKind::Tracked);
        for (faster, name) in [(false, "All speeds"), (true, "Faster only")] {
            let this = cx.weak_entity();
            filter = filter.words(name, name, self.faster == faster, move |_, cx| {
                let _ = this.update(cx, |t, cx| {
                    t.faster = faster;
                    cx.notify();
                });
            });
        }
        let header = h_flex()
            .pb(Space::Small)
            .gap(Space::Medium)
            .line_under(cx)
            .child(detail("Model", w, cx).flex_1())
            .when(!self.narrow(), |v| {
                v.child(detail("Agent", w, cx).w(px(128.0))).child(detail("On your scale", w, cx).w(px(136.0)))
            })
            .child(detail("Usual speed", w, cx).w(px(216.0)));
        let rows = self.speed_rows(&self.speed_filter.read(cx).value());
        let table = v_flex()
            .child(header)
            .when(rows.is_empty(), |v| v.child(look::nothing_to_show("No matching models with speed options")))
            .children(rows.iter().enumerate().map(|(i, row)| self.speed_line(i, row, w, cx)));
        v_flex()
            .gap(Space::XLarge)
            .child(Self::title("Models", "Model speeds", w, cx))
            .child(copy("Usual speed at every effort", "You can still change speed in the composer.", w, cx))
            .child(h_flex().gap(Space::Medium).child(grow().child(search)).child(filter))
            .child(table)
            .child(detail("Only models with a choice of speeds appear here. Existing chats keep their speed.", w, cx))
    }

    fn speed_line(&self, i: usize, row: &Row, w: &Window, cx: &Context<Self>) -> Div {
        let agent = self.all.name(row.agent).to_owned();
        let title = v_flex()
            .min_w_0()
            .flex_1()
            .child(label(row.name.clone(), w).truncate())
            .when(self.narrow(), |v| v.child(detail(agent.clone(), w, cx).truncate()));
        let mut control = h_flex().w(px(216.0));
        let options = row
            .speeds
            .iter()
            .map(|(tier, name)| {
                let this = cx.weak_entity();
                let (agent, model, speed_id) = (row.agent, row.model.clone(), tier.clone());
                let apply = move |_: &mut Window, cx: &mut gpui_kit::App| {
                    let _ = this.update(cx, |t, cx| t.edit(cx, |p| speed(p, agent, model.clone(), speed_id.clone())));
                };
                (name.clone(), tier == &row.current, apply)
            })
            .collect::<Vec<_>>();
        if options.len() > 3 || options.iter().any(|(name, _, _)| name.len() > 10) {
            let name = options.iter().find(|o| o.1).map_or_else(String::new, |o| o.0.clone());
            control = control.child(
                look::button(("speed-menu", i), ButtonKind::Borderless, ControlSize::Small, name)
                    .off(self.saving())
                    .menu(Anchor::TopLeft, move |mut menu, _, _| {
                        for (name, chosen, apply) in options.clone() {
                            menu = menu.row(look::menu_row(name).chosen(chosen).on_choose(apply));
                        }
                        menu
                    }),
            );
        } else {
            let mut picker = look::switch(SwitchKind::Tracked);
            for (j, (name, chosen, apply)) in options.into_iter().enumerate() {
                picker = picker.words(format!("usual-speed-{i}-{j}"), name, chosen, apply);
            }
            control = control.child(picker);
        }
        h_flex()
            .line_under(cx)
            .gap(Space::Medium)
            .min_h(RowSize::Large.height(w))
            .child(title)
            .when(!self.narrow(), |v| {
                v.child(div().w(px(128.0)).truncate().child(agent))
                    .child(detail(row.levels.clone(), w, cx).w(px(136.0)).truncate())
            })
            .child(control)
    }
}

fn tiers(offer: Option<&protocol::capability::settings::ModelOffer>, current: &Speed) -> Vec<(Speed, String)> {
    let mut speeds = vec![Speed::Standard];
    if let Some(o) = offer {
        for s in o.speed_info.iter().flat_map(|info| &info.order).chain(&o.speeds) {
            if s.id().is_some() && o.offers_speed(s) && !speeds.contains(s) {
                speeds.push(s.clone());
            }
        }
    }
    if !speeds.contains(current) {
        speeds.push(current.clone());
    }
    if speeds.len() == 1 {
        return Vec::new();
    }
    speeds
        .into_iter()
        .map(|s| {
            let text = speed_name(&s, offer);
            (s, text)
        })
        .collect()
}
