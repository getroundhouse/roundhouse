//! The design build's made-up cast for a project of several repositories: the made-up hub's first project, drawn as
//! Northwind with three repositories. Only a build named `p-…` draws it.

use gpui_kit::assets::IconName as Lucide;

pub(crate) fn on() -> bool {
    std::env::var("ROUNDHOUSE_BUILT").is_ok_and(|built| built.starts_with("p-"))
}

/// The project that has several repositories, by the name the made-up hub gives it.
pub(crate) fn several(project: &str) -> bool {
    on() && project == "roundhouse"
}

pub(crate) fn project(name: &str) -> String {
    if several(name) { "Northwind".to_owned() } else { name.to_owned() }
}

/// Each of Northwind's repositories: its picture, its name, what a workspace calls it, and where it's kept.
pub(crate) const REPOSITORIES: [(Lucide, &str, &str, &str); 3] = [
    (Lucide::Github, "northwind/ledger", "ledger", "Managed by Roundhouse"),
    (Lucide::Github, "northwind/signals", "signals", "Managed by Roundhouse"),
    (Lucide::Folder, "northwind-ios", "northwind-ios", "~/code/northwind-ios"),
];

/// The repository the workspace in front is in.
pub(crate) const IN: &str = "signals";
