use client_core::workspace_lines::Drawn;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, ElementId, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, LineText, Signal, Space, Work};

use super::{Folds, GroupHeading, MARK_GAP, WorkspaceRow, lines};

#[derive(Clone, Copy)]
pub(crate) enum Task {
    Routes,
    Fares,
    Tickets,
    Map,
    Refunds,
}

impl Task {
    fn row(self, group: &'static str, project: ProjectName, window: &Window, cx: &App) -> look::ListRow {
        let (title, name, signal, work, added, removed) = match self {
            Self::Routes => ("Map step-free routes", "atlas", Signal::Working, Work::NoPr, 1824, 10),
            Self::Fares => ("Update fares", "atlas", Signal::Idle, Work::NoPr, 31, 4),
            Self::Tickets => ("Print tickets", "atlas", Signal::Idle, Work::NoPr, 80, 0),
            Self::Map => ("Add a station map", "guide", Signal::Idle, Work::Open, 64, 12),
            Self::Refunds => ("Explain refunds", "guide", Signal::Working, Work::NoPr, 25, 2),
        };
        let selected = matches!(self, Self::Routes);
        let pointed = matches!(project, ProjectName::Pointed);
        let text = LineText::new(window, cx);
        let archive = pointed.then(|| {
            look::icon_button("archive", ButtonKind::Quiet, ControlSize::Small, Lucide::Archive).tooltip("Archive")
        });
        let changed = Drawn { added, removed, as_last_read: !selected };
        let end = h_flex()
            .flex_none()
            .pl(MARK_GAP)
            .gap(Space::Small)
            .child(lines(format!("{group}-{title}-lines"), changed, &text.code))
            .children(archive);
        let row = WorkspaceRow {
            id: ElementId::Name(format!("{group}-{title}").into()),
            name: title.into(),
            project: (!matches!(project, ProjectName::Heading)).then(|| name.into()),
            mark: (signal, work),
            needs_a_look: matches!(self, Self::Fares | Self::Map),
            selected,
            end: Some(end.into_any_element()),
        };
        row.draw(&text, cx).highlighted(pointed)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ProjectName {
    Heading,
    OnDemand,
    Pointed,
}

#[derive(Clone, Copy)]
pub(crate) enum Group {
    Project,
    ExpandedProject,
    Pointed(Option<Lucide>),
    ExpandedSection(Option<Lucide>, u16),
    Section(Option<Lucide>),
    Folded(Option<Lucide>),
    Automatic,
}

impl Group {
    fn heading(self, name: &'static str, window: &Window, cx: &App) -> AnyElement {
        let icon = match self {
            Self::Project | Self::ExpandedProject => Some(Lucide::Folder),
            Self::Section(icon) | Self::Folded(icon) | Self::ExpandedSection(icon, _) | Self::Pointed(icon) => icon,
            Self::Automatic => return super::automatic_heading(name, window, cx).into_any_element(),
        };
        let folded = matches!(self, Self::Folded(_));
        // An open group's chevron shows only under the pointer, which a picture has none of.
        let pointed = matches!(self, Self::Pointed(_) | Self::ExpandedProject | Self::ExpandedSection(..));
        let fold = Folds { collapsed: folded || pointed, out: if folded { 0.0 } else { 1.0 } };
        let plus = |width, out| super::plus::button(format!("new-in-{name}").into(), px(width), out, window, cx);
        let plus = match self {
            Self::ExpandedProject => plus(289.0, 1.0).on(true),
            Self::ExpandedSection(_, width) => plus(f32::from(width), 1.0).on(true),
            Self::Pointed(_) => plus(289.0, 0.0),
            Self::Project | Self::Section(_) | Self::Folded(_) | Self::Automatic => {
                plus(289.0, 0.0).shown_while_over(name)
            }
        };
        let heading = GroupHeading {
            id: name.into(),
            name: name.into(),
            icon: icon.map(Icon::new),
            attention: usize::from(folded),
            fold: Some(fold),
        };
        heading.draw(plus.into_any_element(), window, cx).into_any_element()
    }
}

pub(crate) fn group(
    kind: Group,
    title: &'static str,
    tasks: &[Task],
    project: ProjectName,
    window: &Window,
    cx: &App,
) -> Div {
    v_flex()
        .gap(Space::XSmall)
        .child(kind.heading(title, window, cx))
        .children(tasks.iter().map(|task| task.row(title, project, window, cx)))
}

#[derive(IntoElement)]
pub struct ProjectTip;

impl RenderOnce for ProjectTip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let row = Task::Map.row("Fare changes", ProjectName::Pointed, window, cx);
        v_flex()
            .w_full()
            .bg(look::colors(cx).sidebar)
            .p(Space::Small)
            .items_center()
            .child(row)
            .child(look::shown_tooltip("Project · guide", None, window, cx))
    }
}
