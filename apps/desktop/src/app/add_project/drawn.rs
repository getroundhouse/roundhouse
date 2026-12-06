use std::ops::Range;

use client_core::add_project::{Listed, Toward};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    Styled as _, TestSupportExt as _, Window, div, px, uniform_list,
};
use look::{ButtonKind, ControlSize, DialogWidth, Space, Type, Typeset as _};

use super::dialog::{Adding, InPlace};
use super::rows;

/// Whatever the list shows, so the address field stays where it is as the list is read, and in sight under a long one.
const LIST: Pixels = px(280.);

const LEAD: &str = "Pick a repository your GitHub accounts can see. Its workspaces clone it.";

pub(super) fn dialog(adding: &Entity<Adding>, folder: Option<InPlace>, cx: &App) -> look::Dialog {
    let state = &adding.read(cx).state;
    let (can_add, waiting) = (state.can_add(), state.adding());
    let confirming = adding.clone();
    let dialog = look::dialog("Add project")
        .lead(LEAD)
        .width(DialogWidth::Wide)
        .child(adding.clone())
        .closes(look::button("cancel-add-project", ButtonKind::Edged, ControlSize::Large, "Cancel"))
        .confirms(
            look::button("add-project-confirm", ButtonKind::Main, ControlSize::Large, "Add")
                .off(!can_add && !waiting)
                .waiting(waiting),
        )
        .on_confirm(move |window, cx| {
            confirming.update(cx, |this, cx| this.add(window, cx));
            false
        });
    match folder {
        Some(folder) => dialog.start(
            look::button("add-project-folder", ButtonKind::Edged, ControlSize::Large, "Choose a Folder…")
                .icon(Lucide::FolderOpen)
                .on_click(move |_, window, cx| {
                    look::close_dialog(window, cx);
                    folder(window, cx);
                }),
        ),
        None => dialog,
    }
}

impl Render for Adding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = look::colors(cx).text_muted;
        let failure = self.state.failure().map(|why| {
            look::banner(look::BannerKind::Error).id("add-project-failure").child(why.to_owned()).into_any_element()
        });
        v_flex()
            .id("add-project-dialog")
            .w_full()
            .gap(Space::Medium)
            .child(
                // Down and Up move the pick through the list from the search, before the search takes them, as the
                // kit's input does for a list it offers.
                div()
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        if this.step(Toward::Next, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        if this.step(Toward::Previous, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        look::field("add-project-search", &self.search, look::FieldKind::Boxed, ControlSize::Large)
                            .icon(IconName::Search),
                    ),
            )
            .child(v_flex().w_full().h(LIST).child(self.list(cx)))
            .child(div().typeset(Type::Detail).text_color(muted).child("Or an address on another host"))
            .child(
                look::field("add-project-address", &self.address, look::FieldKind::Boxed, ControlSize::Large)
                    .icon(IconName::Globe),
            )
            .children(failure)
            .test_support()
    }
}

impl Adding {
    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = match self.state.listed() {
            Listed::NoAccount => return self.no_account(),
            Listed::Reading => {
                let reading = "Reading the repositories your GitHub accounts can see…";
                return look::nothing_to_show(reading).id("add-project-reading").into_any_element();
            }
            Listed::Failed(why) => return unlisted(why, cx),
            Listed::Read { repositories, .. } if repositories.is_empty() => {
                return look::nothing_to_show(nothing_matches(self.state.search()))
                    .id("add-project-none")
                    .into_any_element();
            }
            // A row more, saying the next page is being read, while the hub has more.
            Listed::Read { repositories, after, .. } => repositories.len() + usize::from(after.is_some()),
        };
        let rows = uniform_list("add-project-rows", count, cx.processor(|this, range, _, cx| this.rows(range, cx)));
        div()
            .id("add-project-list")
            .size_full()
            .child(rows.track_scroll(&self.scroll).size_full().p(look::ROWS_INSET))
            .test_support()
            .into_any_element()
    }

    /// Asks for the next page once its row is reached.
    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let listed = self.state.listed().repositories().len();
        if range.end > listed {
            self.more(cx);
        }
        let chosen = self.state.chosen().cloned();
        range
            .map(|at| match self.state.listed().repositories().get(at) {
                Some(seen) => {
                    let who = client_core::add_project::who_can_see(&self.records, seen);
                    let id = seen.id.clone();
                    rows::row(seen, &who, chosen.as_ref() == Some(&seen.id), cx)
                        .on_click(cx.listener(move |this, _, window, cx| this.choose(id.clone(), window, cx)))
                        .into_any_element()
                }
                None => rows::reading_more(cx),
            })
            .collect()
    }

    fn no_account(&self) -> AnyElement {
        let connect = self.connect.clone();
        look::empty(look::EmptyKind::Missing, "No GitHub account")
            .id("add-project-no-account")
            .says("Connect a GitHub account to pick from the repositories it can see, or type an address below.")
            .answer(
                look::button("add-project-connect", ButtonKind::Edged, ControlSize::Large, "Open Settings").on_click(
                    move |_, window, cx| {
                        look::close_dialog(window, cx);
                        connect(window, cx);
                    },
                ),
            )
            .into_any_element()
    }
}

fn unlisted(why: &str, cx: &mut Context<Adding>) -> AnyElement {
    look::empty(look::EmptyKind::Failed, "Couldn't read GitHub")
        .id("add-project-unlisted")
        .says(why.to_owned())
        .answer(
            look::button("add-project-try-again", ButtonKind::Edged, ControlSize::Large, "Try Again")
                .on_click(cx.listener(|this, _, _, cx| this.try_again(cx))),
        )
        .into_any_element()
}

fn nothing_matches(search: &str) -> String {
    match search.trim() {
        "" => "Your GitHub accounts can't see any repository.".to_owned(),
        search => format!("No repository your GitHub accounts can see matches “{search}”."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[spec_link::spec(
        "sidebar/add-project.md",
        "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
    )]
    #[spec_link::spec("sidebar/add-project.md", "the-list-says-why-it-has-no-repositories-to-show", unconfirmed)]
    #[test]
    fn with_nothing_matching_the_list_names_the_search() {
        assert_eq!(nothing_matches(" timber "), "No repository your GitHub accounts can see matches “timber”.");
        assert_eq!(nothing_matches(""), "Your GitHub accounts can't see any repository.");
    }
}
