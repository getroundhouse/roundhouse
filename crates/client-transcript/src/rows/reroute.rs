use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window,
};
use protocol::event::ModelReroute;
use protocol::model::Seq;

use super::{rule_middle, rule_row, turn_end};
use crate::item_key::ItemKey;
use crate::model_names::turn_model_name;

/// The report can arrive between any two steps. Its elapsed time is the same as on the finished turn's card.
pub(crate) fn line(seq: Seq, agent: Option<&str>, route: &ModelReroute, window: &Window, cx: &App) -> AnyElement {
    let what = agent.map_or_else(|| "Request rerouted".to_string(), |name| format!("{name} rerouted a request"));
    let (from, to) = (turn_model_name(&route.from), turn_model_name(&route.to));
    let names = format!("{from} → {to}");
    let when = turn_end::reported(route).map_or_default(|when| format!(" · {when}"));
    let middle = rule_middle(ItemKey::Event(seq, 0).element("rerouted"), window, cx)
        .role(Role::Label)
        .aria_label(format!("{what} from {from} to {to}{when}"));
    let middle = match look::Width::of(window) {
        look::Width::Compact => middle.child(v_flex().items_center().child(format!("{what}{when}")).child(names)),
        look::Width::Regular | look::Width::Wide => middle.child(format!("{what} · {names}{when}")),
    };
    rule_row(middle.test_support())
}
