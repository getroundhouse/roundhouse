use super::line::AROUND_THE_MIDDLE;
use crate::cards::CardKind;
use crate::colors::{Colors, Strength};
use crate::space::Space;

#[test]
fn a_line_on_a_washed_card_is_in_its_colour() {
    let colors = Colors::dark();

    assert_eq!(CardKind::Stopped.line(&colors), Strength::Medium.of(colors.stopped));
    assert_eq!(CardKind::NeedsYou.line(&colors), Strength::Medium.of(colors.needs_you));
    for kind in [CardKind::Over, CardKind::InPlace, CardKind::SidebarStatus, CardKind::Inset, CardKind::Chat] {
        assert_eq!(kind.line(&colors), colors.edge, "{kind:?}");
    }
}

#[test]
fn what_s_in_a_line_s_middle_is_12px_from_it() {
    assert_eq!(AROUND_THE_MIDDLE, Space::Medium);
}
