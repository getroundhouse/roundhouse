//! The app's settings are kept on this machine rather than by a hub, since the app can show several hubs.

#[cfg(test)]
use std::collections::BTreeSet;

#[cfg(test)]
use protocol::model::ProjectId;
#[cfg(test)]
use serde_json::Value;

mod page;
pub(crate) mod speech_speed;
#[cfg(test)]
mod tests;

#[cfg(test)]
use client_core::workspace_order::Sort;
pub(crate) use page::{Asking, FIND_KEY, KEY_CONTEXT, ModelPage, OfHub, PageId, ProjectAction, Releases, page};

#[cfg(test)]
use crate::sounds::Sound;

mod app_settings;
#[cfg(test)]
use app_settings::SettingsFile;
pub(crate) use app_settings::{Settings, change, get, load, observe, observe_in_app};
pub use page::screens;
