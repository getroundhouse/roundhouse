mod host;
mod in_use;

pub(crate) use host::{Hubs, begin_selection, finish_selection, local_view, other_views, select, shown_view, view_of};

#[cfg(test)]
pub(in crate::app) mod tests;
