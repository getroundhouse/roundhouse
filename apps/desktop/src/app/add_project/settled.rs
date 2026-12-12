//! The layout of the dialog the owner chose on 2026-12-11, pending a trial, drawn from made-up choices.

use client_core::add_project::Listed;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::on_boards::{self as parts, Pictured, Says, Slot, Undecided};
use look::{ButtonKind, ControlSize, DialogWidth, IconSizing as _, Space, Type, Typeset as _};

use super::design::{self, Failing, Github, Removes, Settled, Stands, Tail, View};
use super::dialog::Adding;
use super::trial::{For, Sees};
use crate::names::HERE;

/// The rows the box shows before it scrolls: eight and a half, so the half says there are more.
const ROWS_SHOWN: f32 = 8.5;

thread_local! {
    /// Where the rows are scrolled to. The design build keeps it here; the real dialog keeps it with its state.
    static ROWS: gpui_kit::ScrollHandle = gpui_kit::ScrollHandle::new();
}

pub(super) fn rows() -> gpui_kit::ScrollHandle {
    ROWS.with(Clone::clone)
}

/// `trying` is the build tried out in the app, where the buttons do what they say.
pub(super) fn dialog(adding: &Entity<Adding>, settled: &Settled, trying: bool) -> look::Dialog {
    let (title, closes, adds) = match settled.view {
        View::New if settled.editing => ("New repository", "Cancel", "Save"),
        View::New => ("New repository", "Back", "Add repository"),
        View::Repository => ("Repositories", "Cancel", "Save"),
        View::Project if settled.failed() => ("Add project", "Cancel", "Try again"),
        View::Project => ("Add project", "Cancel", "Add project"),
    };
    let nothing = match settled.view {
        View::New => settled.name.is_empty() || settled.asks_for_a_folder(),
        View::Project | View::Repository => settled.mine.is_empty() && settled.ticked.is_empty(),
    };
    let dialog = look::dialog(title).width(DialogWidth::Regular).child(adding.clone());
    let closes = look::button("cancel-add-project", ButtonKind::Edged, ControlSize::Large, closes);
    // The step's own button goes back to the project, where the dialog's would close it.
    let dialog = if trying && settled.view == View::New {
        let adding = adding.downgrade();
        dialog.answer(closes.on_click(move |_, _, cx| {
            let _ = adding.update(cx, |adding, cx| {
                adding.back();
                cx.notify();
            });
        }))
    } else {
        dialog.closes(closes)
    };
    let adding = adding.downgrade();
    dialog
        .confirms(
            look::button("add-project-confirm", ButtonKind::Main, ControlSize::Large, adds)
                .off(nothing)
                .waiting(settled.pressed),
        )
        .on_confirm(move |window, cx| {
            if trying && !nothing {
                let _ = adding.update(cx, |adding, cx| adding.confirmed(window, cx));
            }
            false
        })
}

fn whole(element: impl IntoElement + 'static) -> Undecided {
    Undecided::new(move |_, _| element.into_any_element())
}

fn owner(name: &str) -> SharedString {
    name.split('/').next().unwrap_or_default().to_owned().into()
}

/// What stops the project being added, said under the box.
fn problem(words: String) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = look::colors(cx);
        h_flex()
            .id("add-project-problem")
            .test_support()
            .w_full()
            .gap(Space::Small)
            .items_start()
            .child(
                div().flex_none().pt(gpui_kit::px(1.0)).child(
                    gpui_kit::component::Icon::new(IconName::CircleX)
                        .sized(look::IconSize::Regular, window)
                        .text_color(colors.error),
                ),
            )
            .child(div().flex_1().min_w_0().typeset(Type::Detail, window).text_color(colors.error).child(words))
            .into_any_element()
    })
}

/// A line in the box that stands in for GitHub's rows, with what to do about it at its end.
fn stated(id: &'static str, words: String, answer: Option<look::Button>) -> Undecided {
    Undecided::new(move |window, cx| {
        let muted = look::colors(cx).text_muted;
        h_flex()
            .id(id)
            .test_support()
            .w_full()
            .px(Space::Medium)
            .py(Space::Medium)
            .gap(Space::Medium)
            .items_center()
            .child(div().flex_1().min_w_0().typeset(Type::Detail, window).text_color(muted).child(words))
            .children(answer)
            .into_any_element()
    })
}

impl Adding {
    pub(super) fn settled(&self, settled: &Settled, cx: &mut Context<Self>) -> Vec<Undecided> {
        let name = whole(look::field("add-project-name", &self.address, look::FieldKind::Boxed, ControlSize::Large));
        if settled.view == View::New {
            let name = match &self.trial {
                Some(trial) => whole(look::field(
                    "add-project-new-name",
                    &trial.repo_name,
                    look::FieldKind::Boxed,
                    ControlSize::Large,
                )),
                None => name,
            };
            return self.new_repository(settled, name, cx);
        }
        let mut body = Vec::new();
        if settled.view == View::Project {
            body.push(name);
        }
        if settled.view == View::Project {
            body.push(parts::captioned("Repositories", self.settled_box(settled, cx), ""));
        } else {
            body.push(self.settled_box(settled, cx));
        }
        let failures: Vec<(&str, &str)> = settled
            .stands
            .iter()
            .filter_map(|(name, stands)| match stands {
                Stands::Failed(why) => Some((*name, *why)),
                Stands::Waiting | Stands::Working | Stands::Done => None,
            })
            .collect();
        // One failure is said in full. Several are counted, with nothing more said, since each row's mark says its own.
        let failure = match failures.as_slice() {
            [] => None,
            [(name, why)] => {
                let made = settled.mine.iter().any(|mine| mine.made && mine.name == *name);
                Some(format!("{name} couldn't be {}. {why}", if made { "made" } else { "cloned" }))
            }
            several => Some(format!("{} repositories couldn't be added.", several.len())),
        };
        match (failure, settled.failing) {
            // The line under the box says what's wrong while something is, in place of where clones go.
            (Some(failure), Failing::Line) => body.push(problem(failure)),
            (Some(failure), Failing::Banner) => {
                let banner = look::banner(look::BannerKind::Error).id("add-project-failure").child(failure);
                body.insert(0, whole(banner));
                body.push(self.clones(settled, cx));
            }
            // The choice shows from the start, so it's there to change before the first repository is added.
            _ => body.push(self.clones(settled, cx)),
        }
        body
    }

    /// The step that describes a new repository, in the main view's manner: no labels, and the folder as a quiet
    /// line with a mark that changes it. `settled.github` is how it asks about GitHub.
    fn new_repository(&self, settled: &Settled, name: Undecided, cx: &mut Context<Self>) -> Vec<Undecided> {
        let this = cx.weak_entity();
        let gear = |id: &'static str| {
            let this = this.clone();
            look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, IconName::Settings)
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.choose_folder(For::Parent, window, cx));
                })
                .into_any_element()
        };
        let place = match &self.trial {
            Some(trial) => trial.made_in(settled.name),
            None => "~/code/android".to_owned(),
        };
        // What isn't on GitHub has nowhere to be cloned from, which matters once the hub has another provider.
        let only = match (settled.github, settled.runs) {
            (Github::Local, design::Runs::Both) => format!(" Only workspaces that run directly on {HERE} can use it."),
            _ => String::new(),
        };
        // The first time, there's no folder chosen last to start at, so the line asks for one. The gear chooses it, as
        // it changes it every time after, and the button waits.
        let made = if settled.asks_for_a_folder() {
            parts::said_line("Choose a parent folder for the repository.", Some(gear("add-project-new-in")))
        } else {
            parts::said_line(
                format!("The repository is made in {place} when the project is added.{only}"),
                Some(gear("add-project-new-in")),
            )
        };
        // Where it lands when the one choice under the box says, which the step says and doesn't change. What's on
        // GitHub has a clone here, and what isn't is the repository itself.
        let lands = match settled.clones {
            None => "Its clone is managed by Roundhouse.".to_owned(),
            Some(folder) => {
                let what = if settled.github == Github::Local { "The repository" } else { "Its clone" };
                let named = if settled.name.is_empty() { String::new() } else { format!("/{}", settled.name) };
                format!("{what} is made in {folder}{named} when the project is added.{only}")
            }
        };
        let lands = Undecided::new(move |window, cx| {
            div().id("add-project-new-lands").test_support().child(parts::said_line(lands, None)).into_any_element()
        });
        let ticked = |words: &'static str| {
            Undecided::new(move |window, _| {
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(parts::checkbox(true))
                    .child(div().typeset(Type::Body, window).child(words))
                    .into_any_element()
            })
        };
        let inset = |part: Undecided| whole(div().w_full().pl(gpui_kit::px(24.0)).child(part));
        match settled.github {
            Github::Boxed => vec![
                name,
                made,
                parts::well([parts::well_rows([parts::pick_row(true, "Also on GitHub", "Private · ada_northwind")])]),
            ],
            Github::Opens => vec![
                name,
                made,
                ticked("Create it on GitHub too"),
                inset(parts::select("add-project-new-owner", Lucide::Github, "ada_northwind")),
                inset(ticked("Private")),
            ],
            Github::Owner | Github::Local => {
                let on_github = settled.github != Github::Local;
                let (icon, chosen) =
                    if on_github { (Lucide::Github, settled.owner) } else { (Lucide::Laptop, "Not on GitHub") };
                let whose = settled.owner;
                let owners = self.owners();
                let chooser = this.clone();
                let owner = parts::select_opening("add-project-new-owner", icon, chosen, move |menu, _, _| {
                    let owned = |owner: Option<&'static str>| {
                        let this = chooser.clone();
                        move |_: &mut Window, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| {
                                this.owned_by(owner);
                                cx.notify();
                            });
                        }
                    };
                    let accounts = owners.iter().fold(menu, |menu, name| {
                        let row = look::menu_row(*name).icon(Lucide::Github).chosen(on_github && *name == whose);
                        menu.row(row.on_choose(owned(Some(*name))))
                    });
                    let local = look::menu_row("Not on GitHub").icon(Lucide::Laptop).chosen(!on_github);
                    accounts.separator().row(local.on_choose(owned(None)))
                });
                let named = Undecided::new(move |window, cx| {
                    let faint = look::colors(cx).text_faint;
                    h_flex()
                        .w_full()
                        .gap(Space::Small)
                        .items_center()
                        .child(div().flex_none().w(gpui_kit::px(190.0)).child(owner))
                        .children(
                            on_github
                                .then(|| div().flex_none().typeset(Type::Body, window).text_color(faint).child("/")),
                        )
                        .child(div().flex_1().min_w_0().child(name))
                        .into_any_element()
                });
                if !on_github {
                    // One that isn't on GitHub is the only copy, so while Roundhouse manages clones it says its own
                    // folder. With a folder chosen for everything, it goes there as the rest do.
                    return if settled.clones.is_none() { vec![named, made] } else { vec![named, lands] };
                }
                // An organisation in an enterprise also has Internal, which a person's own account doesn't.
                let enterprise = self.offers_internal(whose);
                let seen = self.trial.as_ref().map_or(Sees::Private, |trial| trial.sees);
                let pictured = |sees: Sees| match sees {
                    Sees::Public => Lucide::Globe,
                    Sees::Internal => Lucide::Building2,
                    Sees::Private => Lucide::Lock,
                };
                let chooser = this.clone();
                let sees = parts::select_opening(
                    "add-project-new-visibility",
                    pictured(seen),
                    seen.words(),
                    move |menu, _, _| {
                        let offered = [Sees::Public, Sees::Internal, Sees::Private];
                        offered.into_iter().filter(|sees| enterprise || *sees != Sees::Internal).fold(
                            menu,
                            |menu, sees| {
                                let this = chooser.clone();
                                let row = look::menu_row(sees.words()).icon(pictured(sees)).chosen(sees == seen);
                                menu.row(row.on_choose(move |_, cx| {
                                    let _ = this.update(cx, |this, cx| {
                                        if let Some(trial) = &mut this.trial {
                                            trial.sees = sees;
                                        }
                                        cx.notify();
                                    });
                                }))
                            },
                        )
                    },
                );
                // Its label is under the owner and its choice under the name, so the two rows read as one grid.
                let visibility = Undecided::new(move |window, cx| {
                    let colors = look::colors(cx);
                    h_flex()
                        .w_full()
                        .gap(Space::Small)
                        .items_center()
                        .child(
                            div()
                                .flex_none()
                                .w(gpui_kit::px(190.0))
                                .typeset(Type::Body, window)
                                .text_color(colors.text_muted)
                                .child("Visibility"),
                        )
                        .child(div().flex_none().invisible().typeset(Type::Body, window).child("/"))
                        .child(div().flex_1().min_w_0().child(sees))
                        .into_any_element()
                });
                vec![named, visibility, lands]
            }
            Github::Quiet => vec![
                name,
                made,
                parts::said_line(
                    "Also made on GitHub, private, as ada_northwind/android.",
                    Some(gear("add-project-new-github")),
                ),
            ],
        }
    }

    /// Where clones go, once there's one to clone, and the mark that changes it.
    fn clones(&self, settled: &Settled, cx: &mut Context<Self>) -> Undecided {
        if !self.local {
            return parts::said_line("The hub manages its own clone of each repository.", None);
        }
        let kept = settled.clones.map(str::to_owned);
        let remembered = self.trial.as_ref().map_or_else(|| "~/code".to_owned(), |trial| trial.remembered.clone());
        let choice = match &kept {
            Some(folder) => format!("Roundhouse puts its clones in {folder}."),
            None => "Roundhouse manages its clones internally.".to_owned(),
        };
        // A folder added where it is comes first, so the line never reads as if it were managed, and the choice is
        // last, beside the gear that changes it. One sentence covers one folder or several, since each row says where
        // its own is.
        let folders = settled.folders();
        let says = if folders.is_empty() { choice } else { format!("Folders you added stay where they are. {choice}") };
        let this = cx.weak_entity();
        let in_folder = kept.is_some();
        let change =
            look::icon_button("add-project-clones", ButtonKind::Borderless, ControlSize::Small, IconName::Settings)
                .menu(Anchor::TopLeft, move |menu: look::Menu, _: &mut Window, _: &mut App| {
                    let kept_in = |folder: Option<String>| {
                        let this = this.clone();
                        move |_: &mut Window, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| {
                                if let Some(trial) = &mut this.trial {
                                    trial.clones.clone_from(&folder);
                                }
                                cx.notify();
                            });
                        }
                    };
                    let chooser = this.clone();
                    // Roundhouse's own, then the person's folders, with nothing more said of either.
                    menu.row(
                        look::menu_row(design::MANAGED)
                            .icon(Lucide::HardDrive)
                            .chosen(!in_folder)
                            .on_choose(kept_in(None)),
                    )
                    .separator()
                    .row(
                        look::menu_row(format!("In {remembered}"))
                            .icon(Lucide::Folder)
                            .chosen(in_folder)
                            .on_choose(kept_in(Some(remembered.clone()))),
                    )
                    .row(look::menu_row("Choose a Folder…").icon(Lucide::FolderOpen).on_choose(
                        move |window, cx| {
                            let _ = chooser.update(cx, |this, cx| this.choose_folder(For::Clones, window, cx));
                        },
                    ))
                });
        parts::said_line(says, Some(change.into_any_element()))
    }

    fn settled_box(&self, settled: &Settled, cx: &mut Context<Self>) -> Undecided {
        let held = |name: &str| settled.held.contains(&name);
        let slot = |name: &str, ticked: bool| match settled.stands(name) {
            // What the project holds already can't be taken out here yet, so it has a tick and no box.
            _ if held(name) => Slot::In,
            Stands::Working => Slot::Working,
            Stands::Done => Slot::Done,
            Stands::Waiting | Stands::Failed(_) => Slot::Box(ticked),
        };
        // A row that isn't in GitHub's list has nowhere to sit unticked, so what takes it out can be a mark.
        let mine_slot = |name: &str| match (slot(name, true), settled.removes) {
            (Slot::Box(_), Removes::Cross) => Slot::Remove,
            (Slot::Box(_), Removes::End) => Slot::In,
            (Slot::Box(_), Removes::BoxSwap) => Slot::BoxThenCross,
            (Slot::Box(_), Removes::TickSwap) => Slot::TickThenCross,
            (slot, _) => slot,
        };
        let why = |name: &str| match settled.stands(name) {
            Stands::Failed(why) => Some(SharedString::from(why)),
            Stands::Waiting | Stands::Working | Stands::Done => None,
        };
        let under = settled.failing == Failing::Under;
        let failed = |name: &str| why(name).filter(|_| under);
        let alert = |name: &str| why(name).filter(|_| !under);
        let mine_row = |mine: &design::Mine| {
            let pictured = match (mine.made, mine.linked) {
                (true, _) => Pictured::Makes(Lucide::FolderPlus),
                (false, true) => Pictured::Owner(owner(mine.name)),
                (false, false) => Pictured::Icon(Lucide::Folder),
            };
            parts::project_row(Says {
                slot: mine_slot(mine.name),
                pictured,
                name: mine.name.into(),
                over: why(mine.name).is_none().then(|| mine.place.into()),
                failed: failed(mine.name),
                linked: mine.linked,
                alert: alert(mine.name),
                // Only a provider that shares the hub's filesystem can use what has no address to clone.
                warns: (settled.runs == design::Runs::Both && !mine.linked).then(|| {
                    format!(
                        "This repository isn't on GitHub, so only workspaces that run directly on {HERE} can use it."
                    )
                    .into()
                }),
                removes: settled.removes == Removes::End && settled.stands(mine.name) == Stands::Waiting,
                // A new repository can still be changed, since nothing is made yet.
                edits: mine.edits && matches!(settled.removes, Removes::BoxSwap | Removes::TickSwap),
                clicked: if held(mine.name) {
                    None
                } else {
                    let name = mine.name;
                    self.does(cx, move |this, _, _| this.take_out(name))
                },
                changed: {
                    let name = mine.name;
                    self.does(cx, move |this, window, cx| this.change(name, window, cx))
                },
            })
        };
        let out = |mine: &&design::Mine| settled.out.contains(&mine.name);
        let mine = settled.mine.iter().filter(|mine| !out(mine)).map(mine_row);
        // One that was unticked stays under what's ticked, so it can be ticked again.
        let unticked = settled.mine.iter().filter(out).map(|mine| {
            let pictured = if mine.made { Pictured::Makes(Lucide::FolderPlus) } else { Pictured::Icon(Lucide::Folder) };
            parts::project_row(Says {
                slot: Slot::Box(false),
                pictured,
                name: mine.name.into(),
                over: Some(mine.place.into()),
                failed: None,
                linked: false,
                alert: None,
                warns: None,
                removes: false,
                edits: false,
                clicked: None,
                changed: None,
            })
        });
        let managed = if self.local { design::MANAGED } else { "Managed by the hub" };
        let cloned_to = settled.clones;
        let from_github = |name: &str, ticked: bool| {
            parts::project_row(Says {
                slot: slot(name, ticked),
                pictured: Pictured::Owner(owner(name)),
                name: name.to_owned().into(),
                over: ticked.then(|| match cloned_to {
                    Some(folder) => format!("{folder}/{}", name.rsplit('/').next().unwrap_or(name)).into(),
                    None => managed.into(),
                }),
                failed: failed(name),
                linked: ticked,
                alert: alert(name),
                warns: None,
                removes: false,
                edits: false,
                clicked: if held(name) {
                    None
                } else {
                    let name = name.to_owned();
                    self.does(cx, move |this, _, _| this.toggle(&name))
                },
                changed: None,
            })
        };
        // What's ticked stays whatever is searched, so a search can't hide what the project will hold.
        let mut rows: Vec<Undecided> =
            mine.chain(settled.ticked.iter().map(|name| from_github(name, true))).chain(unticked).collect();
        let held = |name: &str| settled.ticked.contains(&name) || settled.mine.iter().any(|mine| mine.name == name);
        let search = self.state.search().trim().to_lowercase();
        let mut parts_of = Vec::new();
        let mut searched = true;
        let mut under: Option<Undecided> = None;
        let made_up = self.made_up();
        match (&made_up, self.state.listed()) {
            (Some((names, reading)), _) => {
                let rest: Vec<&str> =
                    names.iter().copied().filter(|name| name.contains(&search) && !held(name)).collect();
                if rest.is_empty() && !search.is_empty() {
                    let none = format!("Nothing on GitHub matches “{}”.", self.state.search().trim());
                    under = Some(stated("add-project-none", none, None));
                }
                rows.extend(rest.iter().map(|name| from_github(name, false)));
                if *reading {
                    under = Some(stated("add-project-more", "Reading more…".to_owned(), None));
                }
            }
            (None, Listed::NoAccount) => {
                searched = false;
                let connect =
                    look::button("add-project-connect", ButtonKind::Edged, ControlSize::Small, "Open Settings");
                under =
                    Some(stated("add-project-no-account", "No GitHub account is connected.".to_owned(), Some(connect)));
            }
            (None, Listed::Failed(why)) => {
                let again = look::button("add-project-try-again", ButtonKind::Edged, ControlSize::Small, "Try again")
                    .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
                under = Some(stated("add-project-unlisted", why.to_owned(), Some(again)));
            }
            (None, Listed::Reading) => {
                let reading = "Loading your repositories from GitHub…".to_owned();
                under = Some(stated("add-project-reading", reading, None));
            }
            (None, Listed::Read { repositories, reading_more, more_failed, .. }) => {
                let listed = repositories.iter().map(|seen| seen.repository.to_string());
                let more = settled.more.iter().filter(|name| name.contains(&search)).map(|name| (*name).to_owned());
                let rest: Vec<String> = listed.chain(more).filter(|name| !held(name)).collect();
                if rest.is_empty() && !search.is_empty() {
                    let none = format!("Nothing on GitHub matches “{}”.", self.state.search().trim());
                    under = Some(stated("add-project-none", none, None));
                }
                rows.extend(rest.iter().map(|name| from_github(name, false)));
                match settled.tail {
                    Tail::Nothing => {}
                    Tail::ReadingMore => {
                        under = Some(stated("add-project-more", "Reading more…".to_owned(), None));
                    }
                    Tail::MoreFailed => {
                        let again =
                            look::button("add-project-more-again", ButtonKind::Edged, ControlSize::Small, "Try again");
                        let why = "Couldn't read the rest: GitHub answered 503 Service Unavailable.".to_owned();
                        under = Some(stated("add-project-more", why, Some(again)));
                    }
                }
                if self.trial.is_some() && *reading_more {
                    under = Some(stated("add-project-more", "Reading more…".to_owned(), None));
                } else if let Some(why) = more_failed.as_ref().filter(|_| self.trial.is_some()) {
                    under = Some(stated("add-project-more", why.clone(), None));
                }
            }
        }
        if searched {
            parts_of.push(parts::searching(
                look::field("add-project-search", &self.search, look::FieldKind::Bare, ControlSize::Large)
                    .icon(IconName::Search),
            ));
            parts_of.push(parts::well_rule());
        }
        let listed = v_flex()
            .id("add-project-rows")
            .w_full()
            .max_h(px(36.0 * ROWS_SHOWN))
            .overflow_y_scroll()
            .track_scroll(&ROWS.with(Clone::clone))
            .children((!rows.is_empty()).then(|| parts::well_rows(rows)))
            .children(under)
            .test_support();
        parts_of.push(whole(listed));
        if self.local {
            parts_of.push(parts::well_rule());
            let folder = self.does(cx, |this, window, cx| this.choose_folder(For::Repository, window, cx));
            let new = self.does(cx, |this, window, cx| this.describe_new(window, cx));
            parts_of.push(parts::well_rows([
                match folder {
                    Some(folder) => parts::doing_row_that(Lucide::FolderOpen, "From a folder…", folder),
                    None => parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                },
                match new {
                    Some(new) => parts::doing_row_that(Lucide::FolderPlus, "New repository…", new),
                    None => parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
                },
            ]));
        }
        parts::well(parts_of)
    }
}
