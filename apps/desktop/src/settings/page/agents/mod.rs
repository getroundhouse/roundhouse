//! The app never works out which login an agent will run under, since that's the hub's to decide.

use super::Asking;

mod account_list;
mod account_menu;
mod card;
mod choosing;
mod defaults;
mod kept;
mod panel;
mod reserving;
mod row;
mod signing_in;
#[cfg(test)]
mod tests;
mod words;

use account_list::Drawing;
#[cfg(test)]
use account_list::listed;
pub(super) use account_list::page;
