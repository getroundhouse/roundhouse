use std::rc::Rc;

use client_core::workspace_lines;
use client_ui::sidebar::{MARK_GAP, WorkspaceRow as SidebarRow};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Popover;
use gpui_kit::base::motion::transition;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement,
    Role, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, LineText, Placed};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::sidebar::Edit;
use protocol::model::WorkspaceId;

use super::{Layout, Standing, drag, standing};
use crate::app::AppView;
use crate::prompt_cache;
use crate::reorder::Hold;

const BUTTON: look::ControlSize = look::ControlSize::Small;
/// The size of the sidebar's icons, so the pencil and the clock at a row's end sit as those do.
const ICON_BOX: look::IconSize = look::IconSize::Large;

pub(super) fn starting(app: &AppView, line_text: &LineText, cx: &mut Context<AppView>) -> AnyElement {
    let Some(start) = &app.starting else { return div().into_any_element() };
    let row = SidebarRow {
        id: ElementId::Name(format!("workspace-{}", start.id).into()),
        name: start.title.clone().into(),
        project: None,
        mark: (look::Signal::SettingUp, look::Work::NoPr),
        needs_a_look: false,
        selected: app.starting_workspace(),
        end: None,
    };
    row.draw(line_text, cx).on_click(cx.listener(|t, _, window, cx| t.return_to_start(window, cx))).into_any_element()
}

pub(super) fn workspace_row(
    app: &AppView,
    workspace: &WorkspaceRow,
    line_text: &LineText,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // While Home shows, it's what's showing, rather than the workspace still selected under it.
    let selected = app.workspace_showing() && app.selected() == Some(&workspace.id);
    let target = client_ui::Destination::Workspace(workspace.id.clone());
    let Standing { signal: mark, work, needs_a_look } = standing(app, workspace, cx);
    let menu = row_menu(app, workspace, |t| &mut t.sidebar.hold, cx);
    let pinned = app.sidebar.sections.pinned.contains(&workspace.id);
    let showing = app.sidebar.hold.last_showing();
    let mixed = showing.is_some_and(|order| (order.layout != Layout::Project || pinned) && order.filter.is_none());
    let project = app.records().project(&workspace.project_id).filter(|_| mixed);
    let says_project = project.is_some();
    let row = SidebarRow {
        id: ElementId::Name(format!("workspace-{}", workspace.id).into()),
        name: workspace.label().to_string().into(),
        project: project.map(|project| project.name.clone().into()),
        mark: (mark, work),
        needs_a_look,
        selected,
        end: details(app, workspace, selected, line_text, window, cx),
    };
    let row = row.draw(line_text, cx);
    // Its project's name shows where it's reached with the keyboard.
    let row = if says_project { row.track_focus(&focus(&workspace.id, window, cx)) } else { row };
    let row = follows_the_pointer(row, &workspace.id, cx)
        .on_click(cx.listener(move |t, _, window, cx| t.go_to(target.clone(), window, cx)));
    let content = row.right_click_menu(menu).into_any_element();
    if app.sidebar.editable { drag::workspace::draggable(content, workspace, pinned, cx) } else { content }
}

/// The warning keeps the press away from its workspace row, so its click toggles the popover.
pub(crate) fn warning_popover(
    id: String,
    trigger: look::Button,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> Popover {
    let opened = window.use_keyed_state(format!("{id}-open"), cx, |_, _| false);
    let open = *opened.read(cx);
    let toggled = opened.clone();
    let trigger = trigger.on_click(cx.listener(move |_, _, _, cx| {
        toggled.update(cx, |state, _| *state = !open);
        cx.notify();
    }));
    Popover::new(id)
        .anchor(Anchor::TopRight)
        .offset(look::Space::XSmall.size())
        .trigger(trigger)
        .open(open)
        .on_open_change(cx.listener(move |_, showing: &bool, _, cx| {
            opened.update(cx, |state, _| *state = *showing);
            cx.notify();
        }))
}

fn details(
    app: &AppView,
    workspace: &WorkspaceRow,
    selected: bool,
    line_text: &LineText,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> Option<AnyElement> {
    let archive = app.archive_warning(workspace, window, cx);
    let comment = app.comment_warning(workspace, selected, window, cx);
    if archive.is_some() || comment.is_some() {
        return Some(h_flex().flex_none().pl(MARK_GAP).children(archive).children(comment).into_any_element());
    }
    let pointing = app.sidebar.pointing_at.as_ref() == Some(&workspace.id);
    let retitling = app.is_retitling(&workspace.id, cx).then_some("Renaming…");
    let waiting = client_core::moving::doing(workspace.status).or(retitling);
    // Not on the workspace showing, whose composer is in view.
    let drafted = !selected
        && match app.panes.get(&workspace.id) {
            Some(pane) => pane.read(cx).has_unsent(workspace.activity.drafted, cx),
            None => workspace.activity.drafted,
        };
    let expiring = app.expiring_in_ms(&workspace.id, look::now_ms(cx));
    let lines = workspace_lines::drawn(workspace.status, app.records().workspace_lines(&workspace.id));
    let end = End { lines, drafted, expiring, pointing, waiting };
    right_end(app, workspace, end, line_text, window, cx)
}

fn focus(id: &WorkspaceId, window: &mut Window, cx: &mut Context<AppView>) -> FocusHandle {
    let key = ElementId::Name(format!("workspace-focus-{id}").into());
    window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
}

fn follows_the_pointer(row: look::ListRow, id: &WorkspaceId, cx: &mut Context<AppView>) -> look::ListRow {
    let (pointed, pressed, let_go) = (id.clone(), id.clone(), id.clone());
    row.on_hover(cx.listener(move |t, hovered: &bool, _, cx| {
        // Leaving one row and coming onto the next can be heard in either order.
        if *hovered {
            t.sidebar.pointing_at = Some(pointed.clone());
        } else if t.sidebar.pointing_at.as_ref() == Some(&pointed) && t.sidebar.pressed.as_ref() != Some(&pointed) {
            t.sidebar.pointing_at = None;
        } else {
            return;
        }
        cx.notify();
    }))
    // A pressed row says the pointer has left at the first move, which the listener above leaves alone, so the button
    // doesn't go and come back around a click. Let go anywhere but over the row, the pointer is taken to have left.
    .on_press(cx.listener(move |t, _, _, _| t.sidebar.pressed = Some(pressed.clone())))
    .on_let_go(cx.listener(|t, _, _, _| t.sidebar.pressed = None))
    .on_let_go_outside(cx.listener(move |t, _, _, cx| {
        if t.sidebar.pressed.as_ref() != Some(&let_go) {
            return;
        }
        t.sidebar.pressed = None;
        if t.sidebar.pointing_at.as_ref() == Some(&let_go) {
            t.sidebar.pointing_at = None;
            cx.notify();
        }
    }))
}

#[derive(Clone, Copy)]
struct End {
    lines: Option<workspace_lines::Drawn>,
    drafted: bool,
    /// How long the soonest to expire of its chats' caches has left, of those about to.
    expiring: Option<i64>,
    pointing: bool,
    waiting: Option<&'static str>,
}

/// Whichever of the pencil and the clock is last rests under the project's button for a new workspace, so no name is
/// cut short for a button that isn't there. None when there's nothing.
fn right_end(
    app: &AppView,
    workspace: &WorkspaceRow,
    end: End,
    line_text: &LineText,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> Option<AnyElement> {
    let muted = look::colors(cx).text_muted;
    let End { lines, drafted, expiring, pointing, waiting } = end;
    let expiring = expiring.filter(|_| waiting.is_none());
    let lines = lines.filter(|_| waiting.is_none());
    let icons = drafted || expiring.is_some();
    let shows = icons || lines.is_some();
    // The kit keeps it for as long as the row is drawn, so it goes on from wherever it has got to.
    let wanted = if pointing && waiting.is_none() { 1.0 } else { 0.0 };
    let came = ElementId::Name(format!("archive-came-{}", workspace.id).into());
    let came = transition(came, wanted, look::motion::fade(), window, cx);
    let button = waiting.is_none() && (pointing || came > 0.0);
    if !shows && !button && waiting.is_none() {
        return None;
    }
    let pencil = Icon::new(Lucide::Pencil).sized(look::IconSize::Regular, window).text_color(muted);
    let pencil = icon_box(pencil, window)
        .id(ElementId::Name(format!("draft-{}", workspace.id).into()))
        .role(Role::Image)
        .aria_label("Draft")
        .test_support();
    let clock = expiring.map(|left_ms| {
        icon_box(prompt_cache::clock(format!("row-cache-{}", workspace.id), left_ms, muted, window), window)
    });
    let lines = lines.map(|drawn| {
        client_ui::sidebar::lines(ElementId::Name(format!("lines-{}", workspace.id).into()), drawn, &line_text.code)
    });
    let icons_drawn =
        h_flex().gap(look::Space::XSmall).children(lines).when(drafted, |d| d.child(pencil)).children(clock);
    let before = if shows || waiting.is_some() { MARK_GAP.size() } else { MARK_GAP.size() * came };
    let end = h_flex().flex_none().pl(before).child(icons_drawn);
    // Text has no padding to keep it off the pencil, as the button has.
    let end = if let Some(waiting) = waiting {
        let doing = doing(format!("doing-{}", workspace.id), waiting, &line_text.detail, cx);
        end.child(div().when(drafted, |d| d.pl(MARK_GAP)).child(doing))
    } else {
        // The icons rest in the middle of the button's place, and end against its box once it has come.
        let rests = if icons { (BUTTON.height(window) - ICON_BOX.size(window)) / 2.0 } else { px(0.0) };
        let room = div().flex_none().h(BUTTON.height(window)).w(rests + (BUTTON.height(window) - rests) * came);
        // The button is whole and in its place from the first frame, over the room that's still opening for it, so a
        // press where it's coming lands on it rather than on the row.
        let button =
            button.then(|| div().absolute().top_0().right_0().opacity(came).child(archive_button(app, workspace, cx)));
        end.relative().child(room).children(button)
    };
    Some(end.into_any_element())
}

fn icon_box(icon: impl IntoElement, window: &Window) -> gpui_kit::Div {
    div().flex_none().size(ICON_BOX.size(window)).flex().items_center().justify_center().child(icon)
}

/// It shows whatever started it, so it's clear the press took.
pub(crate) fn doing(id: String, waiting: &'static str, small: &Placed, cx: &App) -> impl IntoElement {
    let text = small.set(div().flex_none().text_color(look::colors(cx).text_faint).child(waiting));
    div().id(ElementId::Name(id.into())).role(Role::Status).aria_label(waiting).child(text).test_support()
}

/// Drawn only while the pointer is over the row, and as it fades, so no name is cut short to keep room for it.
fn archive_button(app: &AppView, workspace: &WorkspaceRow, cx: &mut Context<AppView>) -> impl IntoElement {
    let id = workspace.id.clone();
    let button = look::icon_button(
        ElementId::Name(format!("archive-{}", workspace.id).into()),
        look::ButtonKind::Quiet,
        look::ControlSize::Small,
        Lucide::Archive,
    );
    let button = if app.selected() == Some(&id) && app.workspace_showing() && app.is_connected() {
        button.tooltip_with_action("Archive", &crate::ArchiveWorkspace, None)
    } else {
        button.tooltip("Archive")
    };
    let button = button
        // So it can't be pressed twice. A disabled button still takes the click, so the row doesn't open instead.
        .off(!app.is_free(cx))
        // A left press stops here, so the row under it isn't pressed, which would open the workspace that's going. A
        // right press goes on to the row's menu.
        .keeps_its_press()
        .on_click(cx.listener(move |t, _, _, cx| t.archive(id.clone(), false, cx)));
    div().flex_none().child(button)
}

/// The same wherever a workspace has a row. `hold` keeps the order of the rows it's among while it's open.
pub(crate) fn row_menu<V: 'static>(
    app: &AppView,
    workspace: &WorkspaceRow,
    hold: fn(&mut AppView) -> &mut Hold<V>,
    cx: &Context<AppView>,
) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
    let this = cx.weak_entity();
    let (to_mark, to_rename, to_retitle, to_archive) = (this.clone(), this.clone(), this.clone(), this.clone());
    let id = workspace.id.clone();
    let (renamed, retitled, archived) = (workspace.id.clone(), workspace.id.clone(), workspace.id.clone());
    let pin = app.sidebar.editable.then(|| {
        let pinned = app.sidebar.sections.pinned.contains(&workspace.id);
        let (app, id) = (this.clone(), workspace.id.clone());
        let toggle: client_ui::Choose = Rc::new(move |_, cx| {
            let edit = Edit::Pin { workspace: id.clone(), pinned: !pinned };
            let _ = app.update(cx, |app, cx| app.edit_sidebar(edit, cx));
        });
        (pinned, toggle)
    });
    let menu = client_ui::WorkspaceMenu {
        pin,
        rename: Rc::new(move |window, cx| {
            let _ = to_rename.update(cx, |t, cx| t.start_renaming(renamed.clone(), window, cx));
        }),
        retitle: Rc::new(move |_, cx| {
            let _ = to_retitle.update(cx, |t, cx| t.regenerate_title(retitled.clone(), cx));
        }),
        archive: Rc::new(move |_, cx| {
            let _ = to_archive.update(cx, |t, cx| t.archive(archived.clone(), false, cx));
        }),
        retitling: app.is_retitling(&workspace.id, cx),
        archiving: !app.is_free(cx),
    }
    .of(workspace, app.is_connected().then(|| app.hub().clone()), this.clone(), move |chats, cx| {
        let view = to_mark.upgrade()?;
        let pane = view.read(cx).panes.get(&id).map(|pane| pane.read(cx));
        let (mark, chats) = client_core::marking::workspace_marking(chats, |chat| {
            pane.map_or_else(|| chat.unread(), |pane| pane.shows_unread(chat))
        })?;
        let to_mark = to_mark.clone();
        Some((
            mark,
            Rc::new(move |_, cx| {
                let _ = to_mark.update(cx, |t, cx| t.mark_chats(mark, chats.clone(), cx));
            }),
        ))
    });
    move |opening, window, cx| {
        let opened = opening.open();
        let _ = this.update(cx, |t, cx| crate::reorder::hold_while_open(t, &opened, hold, cx));
        menu(opening, window, cx)
    }
}
