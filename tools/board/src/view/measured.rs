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
    let (addresses, elements): (Vec<Option<Address>>, Vec<AnyElement>) = children.into_iter().unzip();
    holder
        .on_children_prepainted(move |bounds, _, cx| {
            if !cx.has_global::<Measured>() {
                return;
            }
            let measured = cx.global_mut::<Measured>();
            for (address, bounds) in addresses.iter().zip(bounds) {
                if let Some(address) = address {
                    measured.boxes.insert(address.clone(), bounds);
                }
            }
        })
        .children(elements)
}
