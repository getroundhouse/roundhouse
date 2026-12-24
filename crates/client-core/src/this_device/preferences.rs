use std::collections::HashMap;
use std::path::Path;

use protocol::model::{HubKey, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::SidebarPreferences;
use super::saving::{NotKept, Saver, read_json, write_json};

const FILE: &str = "preferences.json";

/// What a line of a file or a diff does where it's longer than its view is wide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LongLines {
    /// It goes on in the rows under it.
    #[default]
    Wrap,
    /// It runs on past the edge, and the view scrolls sideways to it.
    RunOn,
}

/// A paired hub is identified by its key. No key means this machine's hub.
pub struct Preferences {
    kept: Kept,
    saver: Option<Saver<Kept>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    last_workspaces: ByHub<WorkspaceId>,
    #[serde(skip_serializing_if = "ByHub::is_empty")]
    sidebars: ByHub<Saved<SidebarPreferences>>,
    long_lines: Saved<LongLines>,
    /// What a newer build saved that this one doesn't know, kept so that saving here doesn't lose it.
    #[serde(flatten)]
    others: Map<String, Value>,
}

/// A choice as it's saved: one this build knows, or what a newer build saved that this one can't read, which counts
/// as never chosen and is saved again as it was, so going back a build loses nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Saved<T> {
    Known(T),
    NotRead(Value),
}

impl<T: Default> Default for Saved<T> {
    fn default() -> Self {
        Self::Known(T::default())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ByHub<T> {
    this_machine: Option<T>,
    paired: HashMap<HubKey, T>,
}

impl<T> Default for ByHub<T> {
    fn default() -> Self {
        Self { this_machine: None, paired: HashMap::new() }
    }
}

impl<T> ByHub<T> {
    fn is_empty(&self) -> bool {
        self.this_machine.is_none() && self.paired.is_empty()
    }

    fn on(&self, hub: Option<&HubKey>) -> Option<&T> {
        match hub {
            Some(hub) => self.paired.get(hub),
            None => self.this_machine.as_ref(),
        }
    }

    fn set(&mut self, hub: Option<&HubKey>, value: Option<T>) {
        match (hub, value) {
            (None, value) => self.this_machine = value,
            (Some(hub), Some(value)) => drop(self.paired.insert(hub.clone(), value)),
            (Some(hub), None) => drop(self.paired.remove(hub)),
        }
    }
}

impl Preferences {
    /// What can't be read counts as nothing saved, and goes to `failed`, as what can't be saved does, on the saver's
    /// thread.
    pub fn in_dir(data_dir: &Path, failed: impl Fn(NotKept) + Send + 'static) -> Self {
        let path = data_dir.join(FILE);
        let kept = read_json(&path).unwrap_or_else(|e| {
            failed(e);
            None
        });
        let saver = Saver::start(move |kept| write_json(&path, kept), failed);
        Self { kept: kept.unwrap_or_default(), saver: Some(saver) }
    }

    pub fn in_memory() -> Self {
        Self { kept: Kept::default(), saver: None }
    }

    /// It may have been archived since.
    pub fn last_workspace(&self, hub: Option<&HubKey>) -> Option<&WorkspaceId> {
        self.kept.last_workspaces.on(hub)
    }

    /// `None` forgets the one it was.
    pub fn left_on(&mut self, hub: Option<&HubKey>, workspace: Option<&WorkspaceId>) {
        if self.kept.last_workspaces.on(hub) != workspace {
            self.kept.last_workspaces.set(hub, workspace.cloned());
            self.save();
        }
    }

    /// Start the hubs already on this device with the arrangement they shared before the app saved one per hub.
    pub fn import_sidebar(&mut self, sidebar: &SidebarPreferences, paired: impl Iterator<Item = HubKey>) {
        if !self.kept.sidebars.is_empty() || *sidebar == SidebarPreferences::default() {
            return;
        }
        self.kept.sidebars.this_machine = Some(Saved::Known(sidebar.clone()));
        self.kept.sidebars.paired = paired.map(|key| (key, Saved::Known(sidebar.clone()))).collect();
        self.save();
    }

    pub fn sidebar(&self, hub: Option<&HubKey>) -> Option<&SidebarPreferences> {
        match self.kept.sidebars.on(hub)? {
            Saved::Known(sidebar) => Some(sidebar),
            Saved::NotRead(_) => None,
        }
    }

    pub fn change_sidebar(&mut self, hub: Option<&HubKey>, change: impl FnOnce(&mut SidebarPreferences)) {
        let mut sidebar = self.sidebar(hub).cloned().unwrap_or_default();
        change(&mut sidebar);
        if self.sidebar(hub) != Some(&sidebar) {
            self.kept.sidebars.set(hub, Some(Saved::Known(sidebar)));
            self.save();
        }
    }

    pub fn long_lines(&self) -> LongLines {
        match &self.kept.long_lines {
            Saved::Known(long_lines) => *long_lines,
            Saved::NotRead(_) => LongLines::default(),
        }
    }

    pub fn set_long_lines(&mut self, long_lines: LongLines) {
        if self.kept.long_lines != Saved::Known(long_lines) {
            self.kept.long_lines = Saved::Known(long_lines);
            self.save();
        }
    }

    fn save(&self) {
        if let Some(saver) = &self.saver {
            saver.save(self.kept.clone());
        }
    }

    pub fn saved(&self) -> flume::Receiver<()> {
        match &self.saver {
            Some(saver) => saver.saved(),
            // The sender has gone, so there's nothing to wait for.
            None => flume::bounded(0).1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept_in(dir: &Path) -> Preferences {
        Preferences::in_dir(dir, |failure| panic!("{failure}"))
    }

    fn paired_hub() -> HubKey {
        HubKey::from("hub-one")
    }

    #[test]
    fn each_hub_keeps_its_last_workspace_once_the_app_opens_again() {
        let (dir, paired) = (tempfile::tempdir().unwrap(), paired_hub());
        let (here, there) = (WorkspaceId::from("here"), WorkspaceId::from("there"));
        let mut preferences = kept_in(dir.path());
        assert_eq!(preferences.last_workspace(None), None, "never left on one");

        preferences.left_on(None, Some(&"before".into()));
        preferences.left_on(Some(&paired), Some(&there));
        preferences.left_on(None, Some(&here));
        preferences.saved().recv_timeout(waiting::LIMIT).unwrap();

        let again = kept_in(dir.path());
        assert_eq!(again.last_workspace(None), Some(&here));
        assert_eq!(again.last_workspace(Some(&paired)), Some(&there));
        assert_eq!(again.last_workspace(Some(&HubKey::from("hub-two"))), None, "a hub never shown");
    }

    #[test]
    fn long_lines_wrap_until_they_re_set_to_run_on_which_is_kept_once_the_app_opens_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut preferences = kept_in(dir.path());
        assert_eq!(preferences.long_lines(), LongLines::Wrap);

        preferences.set_long_lines(LongLines::RunOn);
        preferences.saved().recv_timeout(waiting::LIMIT).unwrap();

        assert_eq!(kept_in(dir.path()).long_lines(), LongLines::RunOn);
    }

    #[test]
    fn one_forgotten_isnt_kept_and_the_others_are() {
        let (dir, paired) = (tempfile::tempdir().unwrap(), paired_hub());
        let mut preferences = kept_in(dir.path());
        preferences.left_on(None, Some(&"here".into()));
        preferences.left_on(Some(&paired), Some(&"there".into()));

        preferences.left_on(Some(&paired), None);
        preferences.saved().recv_timeout(waiting::LIMIT).unwrap();

        let again = kept_in(dir.path());
        assert_eq!(again.last_workspace(Some(&paired)), None);
        assert_eq!(again.last_workspace(None), Some(&"here".into()));
    }

    #[test]
    fn whats_saved_that_cant_be_read_is_said_and_counts_as_nothing_saved() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();
        let (said, failed) = flume::unbounded();

        let preferences = Preferences::in_dir(dir.path(), move |failure| drop(said.send(failure)));

        assert!(failed.try_recv().is_ok());
        assert_eq!(preferences.last_workspace(None), None);
    }

    #[test]
    fn saving_keeps_what_a_newer_build_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let newer = r#"{"last_workspaces": {"this_machine": "here"}, "long_lines": "fade", "from_later": [1, 2]}"#;
        std::fs::write(&path, newer).unwrap();

        let mut preferences = kept_in(dir.path());
        assert_eq!(preferences.long_lines(), LongLines::Wrap, "a choice this build can't read counts as never made");
        preferences.left_on(None, Some(&"elsewhere".into()));
        preferences.saved().recv_timeout(waiting::LIMIT).unwrap();

        let saved: Value = read_json(&path).unwrap().unwrap();
        let last_workspaces = serde_json::json!({ "this_machine": "elsewhere", "paired": {} });
        let kept =
            serde_json::json!({ "last_workspaces": last_workspaces, "long_lines": "fade", "from_later": [1, 2] });
        assert_eq!(saved, kept);
    }

    #[test]
    fn those_kept_in_memory_are_kept_while_the_app_is_open_with_nothing_to_wait_for() {
        let mut preferences = Preferences::in_memory();

        preferences.left_on(None, Some(&"here".into()));

        assert_eq!(preferences.last_workspace(None), Some(&"here".into()));
        assert_eq!(preferences.saved().recv_timeout(waiting::LIMIT), Err(flume::RecvTimeoutError::Disconnected));
    }
}
