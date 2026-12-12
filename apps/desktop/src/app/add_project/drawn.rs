use client_core::add_project::Listed;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::on_boards::{self as parts, Undecided};
use look::{ButtonKind, ControlSize, DialogWidth, Space, Type, Typeset as _};

use super::design::{self, Case, Step};
use super::dialog::{Adding, InPlace};

pub(super) fn dialog(adding: &Entity<Adding>, folder: Option<InPlace>, cx: &App) -> look::Dialog {
    let shown = adding.read(cx);
    if let Some(settled) = shown.shown(cx) {
        return super::settled::dialog(adding, &settled, shown.trial.is_some());
    }
    let case = design::case();
    let waiting = adding.read(cx).state.adding();
    let _ = folder;
    let dialog = look::dialog(case.title())
        .width(DialogWidth::Regular)
        .child(adding.clone())
        .closes(look::button("cancel-add-project", ButtonKind::Edged, ControlSize::Large, case.closes()))
        .confirms(
            look::button("add-project-confirm", ButtonKind::Main, ControlSize::Large, case.adds())
                .off(!case.can_add() && !waiting)
                .waiting(waiting),
        )
        .on_confirm(|_, _| false);
    if case.step == Step::GithubAdds {
        dialog.start(look::button("add-project-more", ButtonKind::Edged, ControlSize::Large, "Name it or add more…"))
    } else {
        dialog
    }
}

fn whole(element: impl IntoElement + 'static) -> Undecided {
    Undecided::new(move |_, _| element.into_any_element())
}

impl Render for Adding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let case = design::case();
        self.read_on(&super::settled::rows(), cx);
        let settled = self.shown(cx);
        let body = if let Some(settled) = &settled {
            self.settled(settled, cx)
        } else {
            match case.step {
                Step::Github => vec![self.from_github(&case, false), self.kept_in(&case)],
                Step::GithubThenProject | Step::GithubAdds => {
                    vec![self.from_github(&case, self.local), self.kept_in(&case)]
                }
                Step::Project => vec![self.named("Name"), self.project_list(&case)],
                Step::New => vec![
                    self.named("Name"),
                    self.made_in("Roundhouse makes the folder ~/code/northwind-android."),
                    self.on_github("Also create it on GitHub"),
                ],
                Step::InPlace => {
                    let mut body = vec![self.named_bare(), self.in_place(&case)];
                    body.extend(self.clones_line(!case.ticked.is_empty() && !case.ends));
                    body
                }
                Step::Pick => vec![self.picker(&case)],
                Step::Summary => {
                    let mut body = vec![self.named_bare(), self.summary(&case)];
                    body.extend(self.clones_line(case.own.iter().any(|own| own.icon == Lucide::Github)));
                    body
                }
                Step::Whole => vec![self.named("Name"), self.repositories(&case, cx), self.kept_in(&case)],
                Step::NewStaged => vec![
                    self.named("Name"),
                    self.made_in("The folder ~/code/northwind-android is made when the project is added."),
                    self.on_github("Also on GitHub"),
                ],
            }
        };
        v_flex().id("add-project-dialog").w_full().gap(Space::Large).children(body).test_support()
    }
}

impl Adding {
    fn named(&self, label: &'static str) -> Undecided {
        let field = look::field("add-project-name", &self.address, look::FieldKind::Boxed, ControlSize::Large);
        parts::captioned(label, whole(field), "")
    }

    fn named_bare(&self) -> Undecided {
        whole(look::field("add-project-name", &self.address, look::FieldKind::Boxed, ControlSize::Large))
    }

    /// Where clones go, said quietly once there's one to clone.
    fn clones_line(&self, cloning: bool) -> Option<Undecided> {
        if !cloning {
            return None;
        }
        Some(if self.local {
            parts::chosen_line("add-project-clones", "Clones are managed by Roundhouse.", true)
        } else {
            parts::chosen_line("add-project-clones", "The hub manages its own clone of each repository.", false)
        })
    }

    /// One box: what's ticked first, then the rest of GitHub's list, and under a rule the other places.
    fn in_place(&self, case: &Case) -> Undecided {
        let Listed::Read { repositories, .. } = self.state.listed() else { return parts::well([self.search()]) };
        let names: Vec<String> = repositories.iter().map(|seen| seen.repository.to_string()).collect();
        let (pictures, made) = (case.pictures, case.made);
        if let Some(under) = case.plain {
            let owner =
                |name: &str| -> gpui_kit::SharedString { name.split('/').next().unwrap_or_default().to_owned().into() };
            let own = case.own.iter().map(|own| {
                let linked = own.icon == Lucide::Github;
                let pictured = match (own.new, linked) {
                    (true, _) => parts::Pictured::Makes(Lucide::FolderPlus),
                    (false, true) => parts::Pictured::Owner(owner(own.name)),
                    (false, false) => parts::Pictured::Icon(own.icon.clone()),
                };
                let over = case.over.then(|| own.detail.into());
                parts::plain_row(true, pictured, own.name, under.then(|| own.detail.into()), over, linked)
            });
            let held = |name: &&String| case.own.iter().any(|own| own.name == name.as_str());
            let says = case.over;
            let listed = |ticked: bool| {
                move |name: &String| {
                    let over = (ticked && says).then(|| design::MANAGED.into());
                    parts::plain_row(ticked, parts::Pictured::Owner(owner(name)), name.clone(), None, over, ticked)
                }
            };
            let ticked = names.iter().filter(|name| case.ticked.contains(&name.as_str())).map(listed(true));
            let rest =
                names.iter().filter(|name| !case.ticked.contains(&name.as_str()) && !held(name)).map(listed(false));
            let mut well = vec![
                self.search(),
                parts::well_rule(),
                parts::well_rows(own.chain(ticked).chain(rest).collect::<Vec<_>>()),
            ];
            if self.local {
                well.push(parts::well_rule());
                well.push(parts::well_rows([
                    parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                    parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
                ]));
            }
            return parts::captioned("Repositories", parts::well(well), "");
        }
        if case.ends {
            let owner =
                |name: &str| -> gpui_kit::SharedString { name.split('/').next().unwrap_or_default().to_owned().into() };
            let own = case.own.iter().map(|own| {
                let linked = own.icon == Lucide::Github;
                let pictured = if linked {
                    parts::Pictured::Owner(owner(own.name))
                } else {
                    parts::Pictured::Icon(own.icon.clone())
                };
                let made = if own.new { made } else { parts::Made::No };
                let ends = parts::Ends { place: own.detail.into(), opens: false, linked };
                parts::said_row(true, pictured, own.name, made, Some(ends))
            });
            let held = |name: &&String| case.own.iter().any(|own| own.name == name.as_str());
            let local = self.local;
            let listed = |ticked: bool| {
                move |name: &String| {
                    let place = if local { design::MANAGED } else { "Managed by the hub" };
                    let ends = ticked.then(|| parts::Ends { place: place.into(), opens: local, linked: true });
                    parts::said_row(ticked, parts::Pictured::Owner(owner(name)), name.clone(), parts::Made::No, ends)
                }
            };
            let ticked = names.iter().filter(|name| case.ticked.contains(&name.as_str())).map(listed(true));
            let rest =
                names.iter().filter(|name| !case.ticked.contains(&name.as_str()) && !held(name)).map(listed(false));
            let mut well = vec![
                self.search(),
                parts::well_rule(),
                parts::well_rows(own.chain(ticked).chain(rest).collect::<Vec<_>>()),
            ];
            if self.local {
                well.push(parts::well_rule());
                well.push(parts::well_rows([
                    parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                    parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
                ]));
            }
            return parts::captioned("Repositories", parts::well(well), "");
        }
        let row = move |ticked: bool, icon: Option<Lucide>, name: String, detail: &'static str, new: bool| {
            let owner: gpui_kit::SharedString = name.split('/').next().unwrap_or_default().to_owned().into();
            let made = if new { made } else { parts::Made::No };
            match (pictures, icon) {
                (design::Pictures::None, _) => parts::pick_row(ticked, name, detail),
                (_, Some(icon)) => parts::pictured_row(ticked, parts::Pictured::Icon(icon), name, detail, made),
                (design::Pictures::Owner, None) => {
                    parts::pictured_row(ticked, parts::Pictured::Owner(owner), name, detail, made)
                }
                (design::Pictures::Initial, None) => {
                    parts::pictured_row(ticked, parts::Pictured::Initial(owner), name, detail, made)
                }
            }
        };
        // A folder whose repository is on GitHub is shown as that repository is, and isn't listed again under it.
        let own = case.own.iter().map(|own| {
            let icon = (own.icon != Lucide::Github).then(|| own.icon.clone());
            row(true, icon, own.name.to_owned(), own.detail, own.new)
        });
        let held = |name: &&String| case.own.iter().any(|own| own.name == name.as_str());
        let ticked = names.iter().filter(|name| case.ticked.contains(&name.as_str()));
        let rest = names.iter().filter(|name| !case.ticked.contains(&name.as_str()) && !held(name));
        let rows = own
            .chain(ticked.map(|name| row(true, None, name.clone(), "", false)))
            .chain(rest.map(|name| row(false, None, name.clone(), "", false)));
        let mut well = vec![self.search(), parts::well_rule(), parts::well_rows(rows.collect::<Vec<_>>())];
        if self.local {
            well.push(parts::well_rule());
            well.push(parts::well_rows([
                parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
            ]));
        }
        parts::captioned("Repositories", parts::well(well), "")
    }

    /// Only where a repository comes from. Picking one moves on.
    fn picker(&self, case: &Case) -> Undecided {
        let _ = case;
        let Listed::Read { repositories, .. } = self.state.listed() else { return parts::well([self.search()]) };
        let rows = repositories.iter().map(|seen| parts::doing_row(Lucide::Github, seen.repository.to_string(), ""));
        let mut well = vec![self.search(), parts::well_rule(), parts::well_rows(rows.collect::<Vec<_>>())];
        if self.local {
            well.push(parts::well_rule());
            well.push(parts::well_rows([
                parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
            ]));
        }
        parts::well(well)
    }

    /// The project as it will be added: its repositories, and a row that adds another.
    fn summary(&self, case: &Case) -> Undecided {
        let own = case.own.iter().map(|own| parts::held_row(own.icon.clone(), own.name, own.detail, own.held));
        let rows = own.chain([parts::adding_row("Add repository…")]);
        parts::captioned("Repositories", parts::held_rows(rows.collect::<Vec<_>>()), "")
    }

    /// Where a new repository's folder is made: the folder chosen last, with its own folder in it.
    fn made_in(&self, hint: &'static str) -> Undecided {
        parts::captioned("Create in", parts::select("add-project-new-in", Lucide::Folder, "~/code"), hint)
    }

    /// Whether a new repository gets one on GitHub to push to, and whose.
    fn on_github(&self, words: &'static str) -> Undecided {
        parts::well([parts::well_rows([parts::pick_row(true, words, "Private · ada_northwind")])])
    }

    fn search(&self) -> Undecided {
        parts::searching(
            look::field("add-project-search", &self.search, look::FieldKind::Bare, ControlSize::Large)
                .icon(IconName::Search),
        )
    }

    /// The repositories GitHub listed, each with a checkbox.
    fn listed(&self, case: &Case) -> Vec<Undecided> {
        let Listed::Read { repositories, .. } = self.state.listed() else { return Vec::new() };
        repositories
            .iter()
            .map(|seen| {
                let who = client_core::add_project::who_can_see(&self.records, seen);
                let detail = if seen.private { format!("Private · {who}") } else { who };
                let repository = seen.repository.to_string();
                parts::pick_row(case.ticked.contains(&repository.as_str()), repository, detail)
            })
            .collect()
    }

    /// The project's repositories so far, and under them the places another comes from.
    fn project_list(&self, case: &Case) -> Undecided {
        let sources = [
            parts::doing_row(Lucide::Github, "From GitHub…", ""),
            parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
            parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
        ];
        let sources: Vec<Undecided> = sources.into_iter().take(if self.local { 3 } else { 1 }).collect();
        let well = if case.own.is_empty() {
            vec![parts::well_rows(sources)]
        } else {
            let own = case.own.iter().map(|own| parts::doing_row(own.icon.clone(), own.name, own.detail));
            vec![parts::well_rows(own), parts::well_rule(), parts::well_rows(sources)]
        };
        let hint =
            if self.local { "" } else { "This hub is on another machine, so its repositories come from GitHub." };
        parts::captioned("Repositories", parts::well(well), hint)
    }

    /// What the project holds so far, and under it the places another comes from, each its own thing: GitHub's list
    /// in a well, and the other places as buttons.
    fn repositories(&self, case: &Case, cx: &mut Context<Self>) -> Undecided {
        let mut parts = Vec::new();
        if !case.own.is_empty() {
            let own = case.own.iter().map(|own| parts::held_row(own.icon.clone(), own.name, own.detail, own.held));
            parts.push(parts::held_rows(own));
        }
        parts.push(self.github(case, cx));
        if self.local {
            let folder = look::button("add-project-folder", ButtonKind::Edged, ControlSize::Regular, "From a folder…")
                .icon(Lucide::FolderOpen);
            let new = look::button("add-project-new", ButtonKind::Edged, ControlSize::Regular, "New repository…")
                .icon(Lucide::FolderPlus);
            parts.push(whole(h_flex().gap(Space::Small).child(folder).child(new)));
        }
        parts::captioned("Repositories", whole(v_flex().w_full().gap(Space::Medium).children(parts)), "")
    }

    /// GitHub's list, less what the project holds, or what's in its place while there's none to show.
    fn github(&self, case: &Case, cx: &mut Context<Self>) -> Undecided {
        let in_place = |element: gpui_kit::AnyElement| whole(div().w_full().py(Space::Large).child(element));
        let repositories = match self.state.listed() {
            Listed::NoAccount => {
                let connect =
                    look::button("add-project-connect", ButtonKind::Edged, ControlSize::Regular, "Open Settings");
                let none = look::empty(look::EmptyKind::Missing, "No GitHub account")
                    .id("add-project-no-account")
                    .says("Connect one to pick from the repositories it can see.")
                    .answer(connect);
                return parts::well([in_place(none.into_any_element())]);
            }
            Listed::Failed(why) => {
                let again = look::button("add-project-try-again", ButtonKind::Edged, ControlSize::Regular, "Try Again")
                    .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
                let failed = look::empty(look::EmptyKind::Failed, "Couldn't read GitHub")
                    .id("add-project-unlisted")
                    .says(why.to_owned())
                    .answer(again);
                return parts::well([in_place(failed.into_any_element())]);
            }
            Listed::Reading => {
                let reading = look::nothing_to_show("Reading the repositories your GitHub accounts can see…")
                    .id("add-project-reading");
                return parts::well([self.search(), parts::well_rule(), in_place(reading.into_any_element())]);
            }
            Listed::Read { repositories, .. } => repositories,
        };
        let to_add: Vec<Undecided> = repositories
            .iter()
            .filter_map(|seen| {
                let repository = seen.repository.to_string();
                if case.own.iter().any(|own| own.name == repository) {
                    return None;
                }
                let who = client_core::add_project::who_can_see(&self.records, seen);
                let detail = if seen.private { format!("Private · {who}") } else { who };
                Some(parts::doing_row(Lucide::Plus, repository, detail))
            })
            .collect();
        let rows = if repositories.is_empty() {
            let search = self.state.search().trim().to_owned();
            let none = if search.is_empty() {
                "Your GitHub accounts can't see any repository.".to_owned()
            } else {
                format!("Nothing on GitHub matches “{search}”.")
            };
            in_place(look::nothing_to_show(none).id("add-project-none").into_any_element())
        } else {
            parts::well_rows(to_add)
        };
        parts::well([self.search(), parts::well_rule(), rows])
    }

    /// GitHub's list to pick from. Where the dialog opens on it, the other places a repository comes from are
    /// under it.
    fn from_github(&self, case: &Case, others: bool) -> Undecided {
        let mut well = vec![self.search(), parts::well_rule(), parts::well_rows(self.listed(case))];
        if others {
            well.push(parts::well_rule());
            well.push(parts::well_rows([
                parts::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                parts::doing_row(Lucide::FolderPlus, "New repository…", ""),
            ]));
        }
        parts::well(well)
    }

    /// Where this step's clones are kept: a choice of one, as wide as the list.
    fn kept_in(&self, case: &Case) -> Undecided {
        if !self.local {
            return Undecided::new(|window, cx| {
                div()
                    .typeset(Type::Detail, window)
                    .text_color(look::colors(cx).text_faint)
                    .child("The hub manages its own clone of each repository.")
                    .into_any_element()
            });
        }
        let kept = case.clones;
        let (icon, words) = match kept {
            None => (Lucide::HardDrive, design::MANAGED),
            Some(folder) => (Lucide::Folder, folder),
        };
        parts::captioned("Clone", parts::select_opening("add-project-clones", icon, words, clones_menu(kept)), "")
    }
}

fn clones_menu(kept: Option<&'static str>) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
    move |menu, _, _| {
        menu.width(gpui_kit::px(398.0))
            .row(
                look::menu_row(design::MANAGED)
                    .icon(Lucide::HardDrive)
                    .note("Nothing to look after", look::NoteKind::Detail)
                    .chosen(kept.is_none()),
            )
            .row(
                look::menu_row("In ~/code")
                    .icon(Lucide::Folder)
                    .note("A clone you can open", look::NoteKind::Detail)
                    .chosen(kept.is_some()),
            )
            .separator()
            .row(look::menu_row("Choose a Folder…").icon(Lucide::FolderOpen))
    }
}
