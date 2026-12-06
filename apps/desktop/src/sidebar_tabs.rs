use std::rc::Rc;

use gpui_kit::base::Tabs;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    AllFiles,
    Changes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Read {
    /// The changes haven't been read yet, or not since a tab was clicked.
    #[default]
    NotYet,
    /// The changes couldn't be read, and never have been.
    Failed,
    Nothing,
    Something,
}

/// A workspace that changes nothing shows All files, and one that changes something shows Changes. A tab that's clicked
/// shows instead, until the workspace's first change, since that's when there's something to review.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TabShown {
    clicked: Option<SidebarTab>,
    read: Read,
}

impl TabShown {
    /// `None` until the changes are read or a tab is clicked, so neither tab is marked and then replaced.
    pub(crate) fn tab(self) -> Option<SidebarTab> {
        let by_changes = match self.read {
            Read::NotYet => None,
            Read::Nothing => Some(SidebarTab::AllFiles),
            Read::Failed | Read::Something => Some(SidebarTab::Changes),
        };
        self.clicked.or(by_changes)
    }

    /// What its click reads isn't taken for the workspace's first change, which would show Changes in place of it.
    pub(crate) fn click(&mut self, tab: SidebarTab) {
        self.clicked = Some(tab);
        self.read = Read::NotYet;
    }

    pub(crate) fn read(&mut self, changed: usize) {
        let read = if changed == 0 { Read::Nothing } else { Read::Something };
        if (self.read, read) == (Read::Nothing, Read::Something) {
            self.clicked = None;
        }
        self.read = read;
    }

    /// What was read before still stands.
    pub(crate) fn read_failed(&mut self) {
        if self.read == Read::NotYet {
            self.read = Read::Failed;
        }
    }
}

/// `chosen` is `None`, and neither tab is marked, until the workspace's changes are known.
pub(crate) fn bar(
    chosen: Option<SidebarTab>,
    changed: Option<usize>,
    controls: Option<AnyElement>,
    on_pick: impl Fn(&SidebarTab, &mut Window, &mut App) + 'static,
    _cx: &App,
) -> AnyElement {
    let on_pick = Rc::new(on_pick);
    let count = changed.filter(|n| *n > 0);
    let tabs = [(SidebarTab::AllFiles, "All files", None), (SidebarTab::Changes, "Changes", count)].into_iter().map(
        |(tab, label, count)| {
            let on_pick = on_pick.clone();
            let on_click = move |window: &mut Window, cx: &mut App| on_pick(&tab, window, cx);
            tab_element(tab, label, count, chosen == Some(tab), on_click)
        },
    );
    // A regular bar's, as the chat tabs are, so the two rows of tabs line up across the window.
    look::bar(look::BarKind::Tabs, look::BarSize::Regular)
        .child(Tabs::new("sidebar-tabs").flex().h_full().children(tabs))
        .when_some(controls, look::Bar::end)
        .into_any_element()
}

fn tab_element(
    tab: SidebarTab,
    label: &'static str,
    count: Option<usize>,
    selected: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let id = match tab {
        SidebarTab::Changes => "sidebar-tab-changes",
        SidebarTab::AllFiles => "sidebar-tab-all-files",
    };
    // Muted whether or not it's showing, as the chat tabs' titles are: the underline says which tab is.
    look::tab(id, label, look::TabWidth::Fits)
        .when_some(count, look::Tab::count)
        .showing(selected)
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use SidebarTab::{AllFiles, Changes};

    fn after(shown: &mut TabShown, readings: &[usize]) -> Option<SidebarTab> {
        for changed in readings {
            shown.read(*changed);
        }
        shown.tab()
    }

    #[spec_link::spec(
        "diff/changes.md",
        "a-workspace-that-changes-nothing-shows-all-files-and-one-that-changes-something-shows-changes"
    )]
    #[test]
    fn all_files_shows_for_no_changes_and_changes_for_some() {
        let mut shown = TabShown::default();
        assert_eq!(shown.tab(), None, "neither before they're read");

        assert_eq!(after(&mut shown, &[0]), Some(AllFiles));
        assert_eq!(after(&mut shown, &[2]), Some(Changes), "its first change");
        assert_eq!(after(&mut shown, &[0]), Some(AllFiles), "and once they've gone");
    }

    #[spec_link::spec(
        "diff/changes.md",
        "a-workspace-that-changes-nothing-shows-all-files-and-one-that-changes-something-shows-changes"
    )]
    #[test]
    fn a_tab_clicked_stays_until_a_first_change() {
        let mut shown = TabShown::default();
        shown.read(1);
        shown.click(AllFiles);

        assert_eq!(after(&mut shown, &[1, 2]), Some(AllFiles), "through later changes");
        assert_eq!(after(&mut shown, &[0]), Some(AllFiles), "and their going");
        assert_eq!(after(&mut shown, &[1]), Some(Changes), "until there are changes again");
    }

    #[spec_link::spec(
        "diff/changes.md",
        "a-workspace-that-changes-nothing-shows-all-files-and-one-that-changes-something-shows-changes"
    )]
    #[test]
    fn a_click_that_finds_the_first_change_keeps_its_tab() {
        let mut shown = TabShown::default();
        shown.read(0);

        shown.click(AllFiles);

        assert_eq!(after(&mut shown, &[1]), Some(AllFiles));
    }

    #[spec_link::spec(
        "diff/changes.md",
        "a-workspace-that-changes-nothing-shows-all-files-and-one-that-changes-something-shows-changes"
    )]
    #[test]
    fn changes_that_cant_be_read_show_changes_until_they_can() {
        let mut shown = TabShown::default();

        shown.read_failed();

        assert_eq!(shown.tab(), Some(Changes));
        assert_eq!(after(&mut shown, &[0]), Some(AllFiles));
        shown.read_failed();
        assert_eq!(shown.tab(), Some(AllFiles), "what was read still stands");
    }
}
