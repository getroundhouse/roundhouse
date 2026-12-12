//! The settled design with its clicks working, for the owner to try in the app. `ROUNDHOUSE_BUILT=s-trial` switches it
//! on. Nothing is cloned, made or added: adding plays out on a timer and the dialog closes. While no GitHub account
//! is connected, GitHub's list is the made-up one the pictures have.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use client_core::add_project::Listed;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, AsyncApp, Context, Entity, PathPromptOptions, Subscription, WeakEntity, Window, px};
use look::on_boards::Does;

use super::design::{self, Failing, Github, Mine, Removes, Settled, Stands, Tail, View};
use super::dialog::Adding;

/// GitHub's list while no account is connected: a first page, and a second read at the end of it.
const FIRST: [&str; 5] = ["northwind/signals", "ada/badges", "ada/notes", "northwind/ledger", "railway-club/timetable"];
const SECOND: [&str; 8] = [
    "northwind/payroll",
    "northwind/status-page",
    "railway-club/signalling",
    "railway-club/website",
    "ada/dotfiles",
    "ada/sketches",
    "ada/talks",
    "ada/weather",
];
const OWNERS: [&str; 3] = ["ada_northwind", "northwind", "railway-club"];

thread_local! {
    static KEPT: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// The drawn design takes its words as `&'static str`, so each one the trial makes is kept for good, once.
pub(super) fn kept(words: &str) -> &'static str {
    KEPT.with_borrow_mut(|kept| {
        if let Some(known) = kept.get(words) {
            return *known;
        }
        let known: &'static str = Box::leak(words.to_owned().into_boxed_str());
        kept.insert(known);
        known
    })
}

/// Who can see a new repository on GitHub.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sees {
    Public,
    Internal,
    Private,
}

impl Sees {
    pub(super) fn words(self) -> &'static str {
        match self {
            Sees::Public => "Public",
            Sees::Internal => "Internal",
            Sees::Private => "Private",
        }
    }
}

/// A new repository as its step described it, which its row's pencil opens again.
#[derive(Clone)]
struct Described {
    /// `None` when it isn't on GitHub.
    owner: Option<String>,
    sees: Sees,
    /// Its name without its owner.
    bare: String,
    parent: String,
}

struct Own {
    made: bool,
    new: Option<Described>,
    name: String,
    /// A folder's own place. A new repository's follows the one choice under the box, as [`Trial::place`] says.
    place: String,
    linked: bool,
}

/// What a folder was chosen for.
#[derive(Clone, Copy)]
pub(super) enum For {
    /// A repository to add where it is.
    Repository,
    /// Where clones go.
    Clones,
    /// Where a new repository's folder is made.
    Parent,
}

pub(super) struct Trial {
    /// The step for a new repository is open: on a new one, or on the row of this name to change it.
    new: Option<Option<String>>,
    mine: Vec<Own>,
    ticked: Vec<String>,
    stands: Vec<(String, Stands)>,
    pressed: bool,
    /// `None` while Roundhouse manages them.
    pub(super) clones: Option<String>,
    /// The folder chosen last for clones, which the menu offers again.
    pub(super) remembered: String,
    pub(super) owner: Option<String>,
    pub(super) sees: Sees,
    pub(super) parent: String,
    pub(super) repo_name: Entity<InputState>,
    reading_more: bool,
    more_read: bool,
    _typing: Subscription,
}

impl Trial {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Adding>) -> Self {
        let repo_name = cx.new(|cx| InputState::new(window, cx).placeholder("Repository name"));
        let typing = cx.subscribe(&repo_name, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            new: None,
            mine: Vec::new(),
            ticked: Vec::new(),
            stands: Vec::new(),
            pressed: false,
            clones: None,
            remembered: "~/code".to_owned(),
            owner: Some(OWNERS[0].to_owned()),
            sees: Sees::Private,
            parent: "~/code".to_owned(),
            repo_name,
            reading_more: false,
            more_read: false,
            _typing: typing,
        }
    }

    /// What's made first, then folders used where they are, as the box lists them.
    fn sorted(&self) -> impl Iterator<Item = &Own> {
        self.mine.iter().filter(|own| own.made).chain(self.mine.iter().filter(|own| !own.made))
    }

    fn stands(&self, name: &str) -> Stands {
        self.stands.iter().find(|(row, _)| row == name).map_or(Stands::Waiting, |(_, stands)| *stands)
    }

    fn stand(&mut self, name: &str, stands: Stands) {
        self.stands.retain(|(row, _)| row != name);
        if stands != Stands::Waiting {
            self.stands.push((name.to_owned(), stands));
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.pressed
    }

    /// Where the new repository being described is made.
    pub(super) fn made_in(&self, bare: &str) -> String {
        if bare.is_empty() { self.parent.clone() } else { format!("{}/{bare}", self.parent) }
    }

    /// Where a row is: a folder where it is, and a new repository where the one choice under the box puts it. One
    /// that isn't on GitHub is the only copy, so while Roundhouse manages clones it's in the folder its step said.
    fn place(&self, own: &Own) -> String {
        match (&own.new, &self.clones) {
            (None, _) => own.place.clone(),
            (Some(described), Some(folder)) => format!("{folder}/{}", described.bare),
            (Some(Described { owner: Some(_), .. }), None) => design::MANAGED.to_owned(),
            (Some(described), None) => format!("{}/{}", described.parent, described.bare),
        }
    }
}

fn tilde(path: &Path) -> String {
    let path = path.to_string_lossy();
    match std::env::var("HOME") {
        Ok(home) if path.starts_with(&home) => format!("~{}", &path[home.len()..]),
        _ => path.into_owned(),
    }
}

/// The repository on GitHub a folder's git config names, as `owner/name`.
fn on_github(folder: &Path) -> Option<String> {
    let config = std::fs::read_to_string(folder.join(".git").join("config")).ok()?;
    config.lines().filter_map(|line| line.trim().strip_prefix("url = ")).find_map(|url| {
        let (_, rest) = url.split_once("github.com")?;
        let slug = rest.trim_start_matches([':', '/']).trim_end_matches('/').trim_end_matches(".git");
        (slug.split('/').count() == 2).then(|| slug.to_owned())
    })
}

/// What bringing a row in is, for how long it takes and why it fails when it's made to.
enum Brought {
    Made(Described, String),
    Folder,
    /// Cloned into the folder chosen, as the project is added.
    Cloned,
    /// Only written down: Roundhouse manages its clone, which each machine makes when a workspace first needs it.
    Kept,
}

impl Brought {
    fn takes(&self) -> Duration {
        Duration::from_millis(match self {
            Brought::Made(..) => 800,
            Brought::Folder | Brought::Kept => 300,
            Brought::Cloned => 1400,
        })
    }

    fn why(&self, name: &str) -> Option<String> {
        match self {
            Brought::Made(Described { owner: Some(owner), bare, .. }, _) => {
                Some(format!("{owner} already has a repository called {bare}."))
            }
            Brought::Made(_, place) => Some(format!("There's already a folder at {place}.")),
            Brought::Cloned => Some(format!("{} can't read {name} any more.", OWNERS[0])),
            Brought::Folder | Brought::Kept => None,
        }
    }
}

impl Adding {
    /// The settled design as it stands: the trial's, or the build's made-up one.
    pub(super) fn shown(&self, cx: &gpui_kit::App) -> Option<Settled> {
        let Some(trial) = &self.trial else { return design::settled() };
        let typed = trial.repo_name.read(cx).value();
        Some(Settled {
            view: if trial.new.is_some() { View::New } else { View::Project },
            name: if trial.new.is_some() { kept(typed.trim()) } else { "" },
            mine: trial
                .sorted()
                .map(|own| Mine {
                    made: own.made,
                    name: kept(&own.name),
                    place: kept(&trial.place(own)),
                    linked: own.linked,
                    edits: own.new.is_some(),
                })
                .collect(),
            ticked: trial.ticked.iter().map(|name| kept(name)).collect(),
            more: &[],
            pressed: trial.pressed,
            stands: trial.stands.iter().map(|(name, stands)| (kept(name), *stands)).collect(),
            tail: Tail::Nothing,
            github: if trial.owner.is_some() { Github::Owner } else { Github::Local },
            failing: Failing::Line,
            removes: Removes::BoxSwap,
            out: &[],
            owner: kept(trial.owner.as_deref().unwrap_or_default()),
            editing: matches!(trial.new, Some(Some(_))),
            clones: trial.clones.as_deref().map(kept),
            runs: design::Runs::Here,
            unplaced: false,
            held: &[],
        })
    }

    /// GitHub's made-up list while no account is connected, and whether more of it is being read.
    pub(super) fn made_up(&self) -> Option<(Vec<&'static str>, bool)> {
        let trial = self.trial.as_ref().filter(|_| matches!(self.state.listed(), Listed::NoAccount))?;
        let first = FIRST.iter().chain(design::MORE).copied();
        let second = SECOND.iter().copied().filter(|_| trial.more_read);
        Some((first.chain(second).collect(), trial.reading_more))
    }

    /// The accounts and organisations a new repository can be made under.
    pub(super) fn owners(&self) -> Vec<&'static str> {
        if self.trial.is_none() || self.made_up().is_some() {
            return OWNERS.to_vec();
        }
        let accounts = self.records.github_accounts();
        let own = accounts.iter().map(|account| self.records.github_username(account).to_string());
        let listed = self.state.listed().repositories().iter().filter_map(|seen| {
            let name = seen.repository.to_string();
            name.split('/').next().map(str::to_owned)
        });
        let mut owners: Vec<&'static str> = Vec::new();
        for owner in own.chain(listed) {
            let owner = kept(&owner);
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
        owners
    }

    /// Whether GitHub would offer Internal for `owner`. The trial can't ask it, so the made-up list's enterprise is
    /// northwind, and with a real account it's every owner but the first, which is the person's own.
    pub(super) fn offers_internal(&self, owner: &str) -> bool {
        if self.trial.is_none() || self.made_up().is_some() {
            return owner == OWNERS[1];
        }
        self.owners().first().is_some_and(|own| *own != owner)
    }

    /// A click that does `act` and draws what it changed. `None` outside the trial, where nothing is clicked.
    pub(super) fn does(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Option<Does> {
        self.trial.as_ref()?;
        let this = cx.weak_entity();
        Some(std::rc::Rc::new(move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                act(this, window, cx);
                this.name_follows(window, cx);
                cx.notify();
            });
        }))
    }

    /// The name's field says the name the project will take until one is typed.
    fn name_follows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trial) = &self.trial else { return };
        let first = trial.sorted().next().map(|own| own.name.as_str()).or(trial.ticked.first().map(String::as_str));
        let says = first.map_or("Project name", |first| first.rsplit('/').next().unwrap_or(first)).to_owned();
        self.address.update(cx, |name, cx| name.set_placeholder(says, window, cx));
    }

    pub(super) fn toggle(&mut self, name: &str) {
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.pressed) else { return };
        if matches!(trial.stands(name), Stands::Done | Stands::Working) {
            return;
        }
        trial.stand(name, Stands::Waiting);
        if trial.ticked.iter().any(|ticked| ticked == name) {
            trial.ticked.retain(|ticked| ticked != name);
        } else {
            trial.ticked.push(name.to_owned());
        }
    }

    pub(super) fn take_out(&mut self, name: &str) {
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.pressed) else { return };
        if matches!(trial.stands(name), Stands::Done | Stands::Working) {
            return;
        }
        trial.stand(name, Stands::Waiting);
        trial.mine.retain(|own| own.name != name);
    }

    /// Opens the step for a new repository, on a new one.
    pub(super) fn describe_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.owners().first().map(|owner| (*owner).to_owned());
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.pressed) else { return };
        trial.new = Some(None);
        // A picture can't choose from a menu, so it says to start on Not on GitHub.
        trial.owner = first.filter(|_| std::env::var_os("ROUNDHOUSE_TRIAL_LOCAL").is_none());
        trial.sees = Sees::Private;
        trial.parent.clone_from(&trial.remembered);
        trial.repo_name.update(cx, |name, cx| {
            name.set_value("", window, cx);
            name.focus(window, cx);
        });
    }

    /// Opens the step again on the new repository `name`, to change it.
    pub(super) fn change(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.pressed) else { return };
        let Some(described) = trial.mine.iter().find(|own| own.name == name).and_then(|own| own.new.clone()) else {
            return;
        };
        trial.new = Some(Some(name.to_owned()));
        trial.owner = described.owner;
        trial.sees = described.sees;
        trial.parent = described.parent;
        trial.repo_name.update(cx, |field, cx| {
            field.set_value(described.bare, window, cx);
            field.focus(window, cx);
        });
    }

    pub(super) fn back(&mut self) {
        if let Some(trial) = &mut self.trial {
            trial.new = None;
        }
    }

    pub(super) fn owned_by(&mut self, owner: Option<&str>) {
        let internal = owner.is_some_and(|owner| self.offers_internal(owner));
        let Some(trial) = &mut self.trial else { return };
        trial.owner = owner.map(str::to_owned);
        if trial.sees == Sees::Internal && !internal {
            trial.sees = Sees::Private;
        }
    }

    /// What the dialog's main button does: the step's, or adding the project. Holding Option as it's pressed makes
    /// the first repository that's made or cloned fail, and Shift with it the first two.
    pub(super) fn confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trial) = &self.trial else { return };
        if trial.new.is_some() {
            self.described(window, cx);
        } else {
            let held = window.modifiers();
            // A picture of the trial can't hold a key, so it says how many fail the first time.
            let again = trial.stands.iter().any(|(_, stands)| matches!(stands, Stands::Failed(_)));
            let pictured = std::env::var("ROUNDHOUSE_TRIAL_FAILS").ok().and_then(|fails| fails.parse().ok());
            let pictured = pictured.map(|fails: usize| if again { 0 } else { fails });
            let fails = pictured.unwrap_or(match (held.alt, held.shift) {
                (true, true) => 2,
                (true, false) => 1,
                (false, _) => 0,
            });
            self.add_all(fails, window, cx);
        }
        self.name_follows(window, cx);
        cx.notify();
    }

    fn described(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trial) = &mut self.trial else { return };
        let bare = trial.repo_name.read(cx).value().trim().to_owned();
        let Some(changing) = trial.new.clone() else { return };
        if bare.is_empty() {
            return;
        }
        let described = Described {
            owner: trial.owner.clone(),
            sees: trial.sees,
            bare: bare.clone(),
            parent: trial.parent.clone(),
        };
        let name = match &described.owner {
            Some(owner) => format!("{owner}/{bare}"),
            None => bare.clone(),
        };
        let own = Own {
            made: true,
            linked: described.owner.is_some(),
            place: String::new(),
            new: Some(described),
            name: name.clone(),
        };
        let at = changing.and_then(|old| trial.mine.iter().position(|own| own.name == old));
        match at {
            Some(at) => {
                let old = std::mem::replace(&mut trial.mine[at], own).name;
                trial.stand(&old, Stands::Waiting);
            }
            None => {
                trial.mine.retain(|own| own.name != name);
                trial.mine.push(own);
            }
        }
        trial.new = None;
        trial.repo_name.update(cx, |field, cx| field.set_value("", window, cx));
    }

    fn add_all(&mut self, fails: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.pressed) else { return };
        let mine = trial.sorted().map(|own| {
            let brought = match &own.new {
                Some(described) => Brought::Made(described.clone(), trial.place(own)),
                None => Brought::Folder,
            };
            (own.name.clone(), brought)
        });
        let folder = trial.clones.is_some();
        let cloned =
            trial.ticked.iter().map(|name| (name.clone(), if folder { Brought::Cloned } else { Brought::Kept }));
        // What can't fail goes first and what's made goes last, so a failure leaves as little behind as it can.
        let mut left: Vec<(String, Brought)> =
            mine.chain(cloned).filter(|(name, _)| trial.stands(name) != Stands::Done).collect();
        left.sort_by_key(|(_, brought)| match brought {
            Brought::Folder | Brought::Kept => 0,
            Brought::Cloned => 1,
            Brought::Made(..) => 2,
        });
        if trial.mine.is_empty() && trial.ticked.is_empty() {
            return;
        }
        for (name, _) in &left {
            trial.stand(name, Stands::Waiting);
        }
        trial.pressed = true;
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let mut fails = fails;
            for (name, brought) in left {
                if Self::stood(&this, cx, &name, Stands::Working).is_none() {
                    return;
                }
                // A picture's clock doesn't run, so it doesn't wait.
                if std::env::var_os("ROUNDHOUSE_TRIAL_FAILS").is_none() {
                    cx.background_executor().timer(brought.takes()).await;
                }
                let why = brought.why(&name).filter(|_| fails > 0);
                fails -= usize::from(why.is_some());
                let stands = why.map_or(Stands::Done, |why| Stands::Failed(kept(&why)));
                if Self::stood(&this, cx, &name, stands).is_none() {
                    return;
                }
            }
            let _ = handle.update(cx, |_, window, cx| {
                let added = this.update(cx, |this, cx| {
                    cx.notify();
                    this.trial.as_mut().is_some_and(|trial| {
                        trial.pressed = false;
                        !trial.stands.iter().any(|(_, stands)| matches!(stands, Stands::Failed(_)))
                    })
                });
                // Every repository is in, which is when the project would appear.
                if matches!(added, Ok(true)) {
                    look::close_dialog(window, cx);
                }
            });
        })
        .detach();
    }

    /// `None` once the dialog has gone.
    fn stood(this: &WeakEntity<Self>, cx: &mut AsyncApp, name: &str, stands: Stands) -> Option<()> {
        this.update(cx, |this, cx| {
            if let Some(trial) = &mut this.trial {
                trial.stand(name, stands);
            }
            cx.notify();
        })
        .ok()
    }

    pub(super) fn choose_folder(&mut self, what: For, window: &mut Window, cx: &mut Context<Self>) {
        if self.trial.as_ref().is_none_or(Trial::busy) {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.folder_chosen(what, &path);
                    this.name_follows(window, cx);
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn folder_chosen(&mut self, what: For, path: &Path) {
        let Some(trial) = &mut self.trial else { return };
        let place = tilde(path);
        match what {
            For::Clones => {
                trial.remembered.clone_from(&place);
                trial.clones = Some(place);
            }
            For::Parent => trial.parent = place,
            For::Repository => {
                let linked = on_github(path);
                let folder = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                let name = linked.clone().unwrap_or(folder);
                // A folder whose repository is on GitHub is that repository's row, so it isn't cloned as well.
                trial.ticked.retain(|ticked| *ticked != name);
                trial.mine.retain(|own| own.name != name);
                let made = !path.join(".git").exists();
                trial.mine.push(Own { made, new: None, name, place, linked: linked.is_some() });
            }
        }
    }

    /// Reads more of GitHub's list once the box is scrolled to its end.
    pub(super) fn read_on(&mut self, rows: &gpui_kit::ScrollHandle, cx: &mut Context<Self>) {
        if self.trial.is_none() {
            return;
        }
        let (most, at) = (rows.max_offset().y, -rows.offset().y);
        if most <= px(0.0) || at < most - px(24.0) {
            return;
        }
        if self.made_up().is_none() {
            self.more(cx);
            return;
        }
        let searching = !self.state.search().trim().is_empty();
        let Some(trial) = self.trial.as_mut().filter(|trial| !trial.more_read && !trial.reading_more) else { return };
        if searching {
            return;
        }
        trial.reading_more = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(trial) = &mut this.trial {
                    trial.reading_more = false;
                    trial.more_read = true;
                }
                cx.notify();
            });
        })
        .detach();
    }
}
