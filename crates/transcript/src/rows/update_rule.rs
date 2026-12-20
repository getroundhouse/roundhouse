//! The rule for an agent started on another build names Roundhouse and its worker, which is what moved, so it isn't
//! taken for the agent's CLI or its model updating. The hub records both builds as the agent starts, before it takes
//! the prompt that started it, so the rule is above that prompt.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{AnyElement, App, ParentElement, Role, StatefulInteractiveElement as _, TestSupportExt as _, Window};
use look::IconSizing as _;
use protocol::model::Seq;

use super::{RULE_ICON, rule_middle, rule_row};
use crate::item_key::ItemKey;

pub(super) fn line(seq: Seq, from: &str, build: &str, window: &Window, cx: &App) -> AnyElement {
    let said = format!("Roundhouse chat worker updated from {from} to {build}");
    let middle = rule_middle(ItemKey::Event(seq, 0).element("updated"), window, cx)
        .role(Role::Label)
        .aria_label(said.clone())
        .child(Icon::new(IconName::CircleFadingArrowUp).sized(RULE_ICON, window))
        .child(said)
        .test_support();
    rule_row(middle)
}
