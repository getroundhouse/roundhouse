use super::{CardKind, CardWidth};
use crate::spec_table;

#[test]
fn the_specs_table_has_every_kind_of_card_in_order() {
    let table: Vec<[String; 1]> = spec_table::rows("**Every kind of card, by its name.**");

    let kinds: Vec<[String; 1]> = CardKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, kinds, "docs/spec/components.md's table of kinds of card, against crates/look/src/cards");
}

#[test]
fn the_specs_table_has_every_width_of_card_in_order() {
    let table: Vec<[String; 2]> = spec_table::rows("**Every width of a card, by its name.**");

    let widths: Vec<[String; 2]> = CardWidth::ALL.iter().map(|width| width.written()).collect();
    assert_eq!(table, widths, "docs/spec/components.md's table of a card's widths, against crates/look/src/cards");
}

#[test]
fn only_a_card_over_the_rest_casts_a_shadow_and_each_panel_has_its_own_edge() {
    let shadowed: Vec<CardKind> = CardKind::ALL.iter().copied().filter(|kind| kind.casts_a_shadow()).collect();
    let colors = crate::Colors::dark();
    let surfaces = crate::Surfaces::from(&colors);
    let edged: Vec<_> =
        CardKind::ALL.iter().filter_map(|&kind| kind.edge(&colors, &surfaces).map(|edge| (kind, edge))).collect();

    assert_eq!(shadowed, [CardKind::Over]);
    assert_eq!(
        edged,
        [
            (CardKind::Over, colors.edge),
            (CardKind::InPlace, surfaces.panel_edge),
            (CardKind::SidebarStatus, surfaces.sidebar_status_edge),
            (CardKind::Inset, colors.edge),
        ]
    );
    assert!(surfaces.panel.l < surfaces.panel_edge.l && surfaces.panel_edge.l < colors.edge.l);
}

#[test]
fn a_status_is_two_grey_steps_above_its_page_or_sidebar() {
    let colors = crate::Colors::dark();
    let surfaces = crate::Surfaces::from(&colors);
    let greys = colors.greys();
    let step = |color| greys.iter().position(|grey| grey.color == color).unwrap();
    let fill = CardKind::SidebarStatus.surface(&colors, &surfaces);
    assert_eq!(step(colors.inset), step(colors.pane) + 2);
    assert_eq!(step(fill), step(colors.sidebar) + 2);
    assert!(fill.l < surfaces.sidebar_status_edge.l && surfaces.sidebar_status_edge.l < colors.edge.l);
}
