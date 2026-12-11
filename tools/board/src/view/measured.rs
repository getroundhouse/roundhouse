//! Where each element was laid out, recorded as the board is drawn by the boxes that hold them, so what's measured is
//! what's drawn: nothing is added to the layout to measure it.

use std::collections::HashMap;

use gpui_kit::{AnyElement, Bounds, Div, Global, ParentElement as _, Pixels};

use crate::model::Address;

/// Each element's box, in the window, by its address.
#[derive(Clone, Debug, Default)]
pub(crate) struct Measured {
    pub(crate) boxes: HashMap<Address, Bounds<Pixels>>,
}

impl Global for Measured {}

/// `holder` with `children` in it, each with the address it's measured by, if it has one.
pub(super) fn holding(holder: Div, children: Vec<(Option<Address>, AnyElement)>) -> Div {
    holding_spans(holder, children, Vec::new())
}

/// [`holding`], with each of `spans` measured as the box round the children at its indices, such as an option drawn
/// as a grid's column of cells.
pub(super) fn holding_spans(
    holder: Div,
    children: Vec<(Option<Address>, AnyElement)>,
    spans: Vec<(Address, Vec<usize>)>,
) -> Div {
    let (addresses, elements): (Vec<Option<Address>>, Vec<AnyElement>) = children.into_iter().unzip();
    holder
        .on_children_prepainted(move |bounds, _, cx| {
            if !cx.has_global::<Measured>() {
                return;
            }
            let measured = cx.global_mut::<Measured>();
            for (address, bounds) in addresses.iter().zip(&bounds) {
                if let Some(address) = address {
                    measured.boxes.insert(address.clone(), *bounds);
                }
            }
            for (address, held) in &spans {
                let round =
                    held.iter().filter_map(|&index| bounds.get(index)).copied().reduce(|all, one| all.union(&one));
                if let Some(round) = round {
                    measured.boxes.insert(address.clone(), round);
                }
            }
        })
        .children(elements)
}
