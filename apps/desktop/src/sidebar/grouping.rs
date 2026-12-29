use std::collections::{BTreeMap, HashMap, HashSet};

use client_core::this_device::SidebarPreferences;
use client_core::workspace_order::Sort;
use gpui_kit::App;
use protocol::model::{ProjectId, Workspace, WorkspaceId, WorkspaceStatus};

use super::drag::workspace::{Action, Targets};
use super::fold::Fold;
use super::{Layout, Line, drag, has_line, lists};
use crate::app::AppView;

/// The order here is the reading order, newest dates first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Group {
    Pinned,
    Others,
    Unsorted,
    NeedsYou,
    Working,
    Idle,
    Today,
    Yesterday,
    LastWeek,
    Earlier,
}

impl Group {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Others => "Other workspaces",
            Self::Unsorted => "Unsorted",
            Self::NeedsYou => "Needs you",
            Self::Working => "Working",
            Self::Idle => "Idle",
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::LastWeek => "Previous 7 days",
            Self::Earlier => "Earlier",
        }
    }

    fn status(app: &AppView, workspace: &Workspace) -> Self {
        let chats = app.records().sessions(&workspace.id);
        if client_core::marking::waiting_on_you(chats) {
            return Self::NeedsYou;
        }
        if workspace.status == WorkspaceStatus::Creating {
            return Self::Working;
        }
        match client_ui::workspace_signal(workspace, chats) {
            look::Signal::SettingUp | look::Signal::Working => Self::Working,
            look::Signal::Background | look::Signal::Failed | look::Signal::Idle => Self::Idle,
        }
    }

    fn date(days: Option<i64>) -> Self {
        match days {
            Some(..=0) => Self::Today,
            Some(1) => Self::Yesterday,
            Some(2..=7) => Self::LastWeek,
            Some(8..) | None => Self::Earlier,
        }
    }
}

/// Pins come before the numbered groups. Sections and projects never appear together.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Bucket {
    Pinned,
    Project(usize),
    Section(usize),
    Automatic(Group),
}

#[derive(PartialEq, Eq)]
pub(super) struct Order {
    pub(super) layout: Layout,
    pub(super) sort: Sort,
    pub(super) filter: Option<ProjectId>,
}

impl Order {
    pub(super) fn new(app: &AppView, prefs: &SidebarPreferences) -> Self {
        let layout = match prefs.layout {
            Layout::Sections if app.sidebar.without_sections => Layout::Project,
            layout => layout,
        };
        let sort = if layout == Layout::Recent { Sort::LastActive } else { prefs.sort };
        let filter =
            prefs.filter.clone().filter(|id| app.records().project(id).is_some_and(|p| p.archived_at_ms.is_none()));
        Self { layout, sort, filter }
    }

    pub(super) fn fold(&self, index: usize, app: &AppView, prefs: &SidebarPreferences) -> Fold {
        match self.layout {
            Layout::Project => {
                let id = &app.records().projects()[index].id;
                Fold::of(prefs.collapsed_projects.contains(id), app.sidebar.folding.contains(id))
            }
            Layout::Sections => {
                let id = &app.sidebar.sections.sections[index].id;
                Fold::of(prefs.collapsed_sections.contains(id), app.sidebar.folding_sections.contains(id))
            }
            Layout::Status | Layout::Recent => Fold::Open,
        }
    }

    fn sorted(&self, app: &AppView, cx: &App) -> Vec<usize> {
        let all = app.records().workspaces();
        let mut indices: Vec<_> = (0..all.len())
            .filter(|&i| has_line(&all[i]) && self.filter.as_ref().is_none_or(|id| id == &all[i].project_id))
            .collect();
        self.sort.sort(&mut indices, all);
        if let Some(held) = app.sidebar.hold.held(self, cx.background_executor().now()) {
            crate::reorder::keep_held(&mut indices, all, held);
        }
        indices
    }

    fn starting<'a>(
        &self,
        app: &'a AppView,
        project_at: &HashMap<&ProjectId, usize>,
        groups: &mut BTreeMap<Bucket, Vec<Line>>,
    ) -> Option<&'a WorkspaceId> {
        let start = app.starting.as_ref()?;
        let id = start.id.as_ref()?;
        if self.filter.as_ref().is_none_or(|project| *project == start.project)
            && let Some(&at) = project_at.get(&start.project)
        {
            let group = match self.layout {
                Layout::Project => Bucket::Project(at),
                Layout::Sections => app
                    .sidebar
                    .sections
                    .sections
                    .iter()
                    .position(|section| Some(&section.id) == start.section.as_ref())
                    .map_or(Bucket::Automatic(Group::Unsorted), Bucket::Section),
                Layout::Status => Bucket::Automatic(Group::Working),
                Layout::Recent => Bucket::Automatic(Group::Today),
            };
            groups.entry(group).or_default().push(Line::Starting);
        }
        Some(id)
    }

    /// Sort once, then distribute rows. A pin takes precedence over membership without changing it.
    pub(super) fn lines(&self, app: &AppView, prefs: &SidebarPreferences, cx: &App) -> (Vec<Line>, Targets) {
        let projects = app.records().projects();
        let order = drag::ordered(projects, &prefs.project_order);
        let mut groups = BTreeMap::<Bucket, Vec<Line>>::new();
        let mut project_at = HashMap::new();
        for (at, &index) in order.iter().enumerate() {
            let id = &projects[index].id;
            project_at.insert(id, at);
            if self.layout == Layout::Project && self.filter.as_ref().is_none_or(|filter| filter == id) {
                groups.insert(Bucket::Project(at), Vec::new());
            }
        }
        let section_of = self.sections(app, &mut groups);
        let pinned: HashSet<_> = app.sidebar.sections.pinned.iter().collect();
        let mut with_pins = HashSet::new();
        let now = look::now_ms(cx);
        let mut dragging = None;
        let starting = self.starting(app, &project_at, &mut groups);
        for index in self.sorted(app, cx) {
            let workspace = &app.records().workspaces()[index];
            // The subscription may publish both Creating and Ready before the create reply.
            if starting == Some(&workspace.id) {
                continue;
            }
            let Some(&at) = project_at.get(&workspace.project_id) else { continue };
            let home = || match self.layout {
                Layout::Project => Bucket::Project(at),
                Layout::Sections => {
                    section_of.get(&workspace.id).copied().unwrap_or(Bucket::Automatic(Group::Unsorted))
                }
                Layout::Status => Bucket::Automatic(Group::status(app, workspace)),
                Layout::Recent => {
                    Bucket::Automatic(Group::date(look::days_apart(workspace.last_active_at_ms(), now, cx)))
                }
            };
            let is_pin = pinned.contains(&workspace.id);
            if let Some(drag) = &app.sidebar.workspace_drag
                && drag.id == workspace.id
                && drag.pinned == is_pin
            {
                let origin = home();
                dragging = Some((is_pin, origin));
                if is_pin {
                    groups.entry(origin).or_default();
                }
            }
            let group = if is_pin {
                with_pins.insert(at);
                Bucket::Pinned
            } else {
                home()
            };
            groups.entry(group).or_default().push(if lists(workspace) {
                Line::Workspace(index)
            } else {
                Line::Creating(index)
            });
        }
        let (mut lines, targets) = self.flatten(groups, &order, &with_pins, dragging);
        app.preview_group_move(&mut lines);
        (lines, targets)
    }

    fn sections<'a>(
        &self,
        app: &'a AppView,
        groups: &mut BTreeMap<Bucket, Vec<Line>>,
    ) -> HashMap<&'a WorkspaceId, Bucket> {
        let mut section_of = HashMap::new();
        if self.layout == Layout::Sections {
            for (index, section) in app.sidebar.sections.sections.iter().enumerate() {
                groups.insert(Bucket::Section(index), Vec::new());
                section_of.extend(section.workspaces.iter().map(|id| (id, Bucket::Section(index))));
            }
            groups.insert(Bucket::Automatic(Group::Unsorted), Vec::new());
        }
        section_of
    }

    fn flatten(
        &self,
        groups: BTreeMap<Bucket, Vec<Line>>,
        order: &[usize],
        with_pins: &HashSet<usize>,
        dragging: Option<(bool, Bucket)>,
    ) -> (Vec<Line>, Targets) {
        let mut lines = Vec::new();
        let first_pin = matches!(dragging, Some((false, _))) && with_pins.is_empty();
        let mut targets = Targets { first_pin, lines: HashMap::new() };
        for (group, rows) in groups {
            let start = lines.len();
            match group {
                Bucket::Project(at) => {
                    if self.filter.is_none() {
                        lines.push(Line::Project(order[at]));
                    } else if (!rows.is_empty() || dragging.is_some()) && !with_pins.is_empty() {
                        lines.push(Line::Automatic(Group::Others));
                    }
                    if rows.is_empty() && !with_pins.contains(&at) {
                        lines.push(Line::Empty(order[at]));
                    }
                }
                Bucket::Section(index) => lines.push(Line::Section(index)),
                Bucket::Pinned => lines.push(Line::Automatic(Group::Pinned)),
                Bucket::Automatic(group) => lines.push(Line::Automatic(group)),
            }
            lines.extend(rows);
            if let Some((pinned, home)) = dragging
                && let Some(action) = Action::for_drop(pinned, home, group)
            {
                targets.lines.extend(lines[start..].iter().map(|&line| (line, action)));
            }
        }
        (lines, targets)
    }
}

pub(super) fn in_order(app: &AppView, cx: &App, include_folded: bool) -> Vec<WorkspaceId> {
    let prefs = app.sidebar_preferences(cx);
    let order = Order::new(app, prefs);
    let (lines, _) = order.lines(app, prefs, cx);
    let folds = super::fold::folds(&lines, |at| order.fold(at, app, prefs));
    lines
        .into_iter()
        .zip(folds)
        .filter_map(|(line, fold)| match line {
            Line::Workspace(w) if include_folded || !fold.collapsed() => Some(app.records().workspaces()[w].id.clone()),
            _ => None,
        })
        .collect()
}

#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    pub(super) attention: usize,
    pub(super) unread: usize,
}

/// Count a folded group's children before leaving them out of the drawing. During a fold the heading
/// already owns its unread count, even while part of a row is still visible.
pub(super) fn visible(app: &mut AppView, lines: &mut Vec<Line>, order: &Order, prefs: &SidebarPreferences, cx: &App) {
    let mut counts = vec![
        Counts::default();
        match order.layout {
            Layout::Sections => app.sidebar.sections.sections.len(),
            Layout::Project => app.records().projects().len(),
            Layout::Status | Layout::Recent => 0,
        }
    ];
    let mut parent = None;
    lines.retain(|&line| {
        if !line.is_workspace() {
            parent = match line {
                Line::Project(index) | Line::Section(index) => Some((index, order.fold(index, app, prefs))),
                _ => None,
            };
            return true;
        }
        let Some((at, fold)) = parent else { return true };
        if fold.collapsed()
            && let Line::Workspace(w) = line
        {
            let workspace = &app.records().workspaces()[w];
            let chats = app.records().sessions(&workspace.id);
            let unread = client_core::marking::has_unread(workspace, chats, app.shows_unread(&workspace.id, cx));
            counts[at].attention += usize::from(unread || client_core::marking::waiting_on_you(chats));
            counts[at].unread += usize::from(unread);
        }
        fold.has_lines()
    });
    app.sidebar.counts = counts;
}

#[cfg(test)]
mod tests {
    use super::Group;

    #[test]
    fn recent_groups_use_local_days_and_keep_future_dates_with_today() {
        use Group::{Earlier, LastWeek, Today, Yesterday};
        let days = [Some(-1), Some(0), Some(1), Some(2), Some(7), Some(8), None];
        assert_eq!(days.map(Group::date), [Today, Today, Yesterday, LastWeek, LastWeek, Earlier, Earlier]);
    }
}
