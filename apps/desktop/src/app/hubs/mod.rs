mod host;
mod in_use;

pub(crate) use host::{
    Hubs, SwitchHub, begin_selection, connect_allowed, finish_selection, local_view, other_views, select,
    selection_current, shown_view, switch, view_of,
};
pub(crate) use in_use::in_use;

#[cfg(test)]
pub(crate) mod tests;
