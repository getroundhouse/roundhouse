//! Made-up choices for the design's pictures of this dialog, by the name the gallery draws the build under.

use gpui_kit::assets::IconName as Lucide;
use look::on_boards::Held;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Step {
    /// The project: its name, its repositories so far, and the places another comes from.
    Project,
    /// Picking from GitHub, as a step the project's list opens.
    Github,
    /// Picking from GitHub as what the dialog opens on, with the project's list as the step after.
    GithubThenProject,
    /// Picking from GitHub as what the dialog opens on, where its button adds the project.
    GithubAdds,
    /// Making a new repository.
    New,
    /// One view: the name, what the project holds so far, and under that the places another comes from, with
    /// GitHub's list open among them. Nothing is cloned or made until the project is added.
    Whole,
    /// One box, ticked in place: what's ticked is first in it, and where clones go is a quiet line under it.
    InPlace,
    /// Only the places a repository comes from. Picking one moves on to [`Step::Summary`].
    Pick,
    /// The project as it will be added: its name, its repositories, and a row that adds another.
    Summary,
    /// Describing a new repository for [`Step::Whole`], which makes it when the project is added.
    NewStaged,
}

/// A repository the project holds, by its own row.
pub(super) struct Own {
    pub(super) icon: Lucide,
    pub(super) name: &'static str,
    pub(super) detail: &'static str,
    pub(super) held: Held,
    /// It doesn't exist yet, and is made when the project is added.
    pub(super) new: bool,
}

pub(super) struct Case {
    pub(super) step: Step,
    pub(super) name: &'static str,
    /// Repositories on GitHub that are ticked, by owner and name.
    pub(super) ticked: &'static [&'static str],
    pub(super) own: Vec<Own>,
    /// The folder chosen for clones. `None` while Roundhouse manages them.
    pub(super) clones: Option<&'static str>,
    /// Adding was tried and one of the repositories couldn't be brought in.
    pub(super) failed: bool,
    /// What a row shows for its owner.
    pub(super) pictures: Pictures,
    /// How a row says its repository is made when the project is added.
    pub(super) made: look::on_boards::Made,
    /// Each ticked row says where it is and whether it's linked to GitHub, and no line under the box says where
    /// clones go.
    pub(super) ends: bool,
    /// Rows keep their end for the mark of GitHub alone. `Some(true)` puts a row's folder under its name.
    pub(super) plain: Option<bool>,
    /// A row says where it is at its end while the pointer is over it.
    pub(super) over: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pictures {
    None,
    Owner,
    Initial,
}

impl Case {
    /// What the name's field says while nothing is typed.
    pub(super) fn named_for(&self) -> Option<&'static str> {
        match self.step {
            Step::New | Step::NewStaged => Some("Repository name"),
            Step::Project | Step::Whole | Step::InPlace | Step::Summary => {
                let first = self.own.first().map(|own| own.name).or(self.ticked.first().copied())?;
                Some(first.rsplit('/').next().unwrap_or(first))
            }
            Step::Github | Step::GithubThenProject | Step::GithubAdds | Step::Pick => None,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match self.step {
            Step::Project | Step::GithubThenProject | Step::GithubAdds | Step::Whole => "Add project",
            Step::InPlace | Step::Pick | Step::Summary => "Add project",
            Step::Github => "Add from GitHub",
            Step::New | Step::NewStaged => "New repository",
        }
    }

    pub(super) fn closes(&self) -> &'static str {
        match self.step {
            Step::Project | Step::GithubThenProject | Step::GithubAdds | Step::Whole => "Cancel",
            Step::InPlace | Step::Pick | Step::Summary => "Cancel",
            Step::Github | Step::New | Step::NewStaged => "Back",
        }
    }

    pub(super) fn can_add(&self) -> bool {
        match self.step {
            Step::Project | Step::Whole | Step::Summary => !self.own.is_empty(),
            Step::InPlace => !self.own.is_empty() || !self.ticked.is_empty(),
            Step::Pick => false,
            Step::Github | Step::GithubThenProject | Step::GithubAdds => !self.ticked.is_empty(),
            Step::New | Step::NewStaged => !self.name.is_empty(),
        }
    }

    pub(super) fn adds(&self) -> String {
        match (self.step, self.ticked.len()) {
            (Step::Whole, _) if self.failed => "Try again".to_owned(),
            (Step::Project | Step::GithubAdds | Step::Whole, _) => "Add project".to_owned(),
            (Step::InPlace | Step::Pick | Step::Summary, _) => "Add project".to_owned(),
            (Step::NewStaged, _) => "Add repository".to_owned(),
            (Step::GithubThenProject, _) => "Next".to_owned(),
            (Step::New, _) => "Create repository".to_owned(),
            (Step::Github, 0 | 1) => "Add repository".to_owned(),
            (Step::Github, several) => format!("Add {several} repositories"),
        }
    }
}

fn of(step: Step) -> Case {
    Case {
        step,
        name: "",
        ticked: &[],
        own: Vec::new(),
        clones: None,
        failed: false,
        pictures: Pictures::None,
        made: look::on_boards::Made::No,
        ends: false,
        plain: None,
        over: false,
    }
}

fn github(name: &'static str, detail: &'static str) -> Own {
    Own { icon: Lucide::Github, name, detail, held: Held::Waiting, new: false }
}

fn folder(name: &'static str, detail: &'static str) -> Own {
    Own { icon: Lucide::Folder, name, detail, held: Held::Waiting, new: false }
}

pub(super) const MANAGED: &str = "Managed by Roundhouse";

pub(super) fn case() -> Case {
    let built = std::env::var("ROUNDHOUSE_BUILT").unwrap_or_default();
    let picked: &[&str] = &["northwind/signals"];
    match built.split('.').next().unwrap_or_default() {
        "b-github" | "b-where" => Case { ticked: picked, ..of(Step::Github) },
        "c-github" => Case { ticked: picked, ..of(Step::GithubThenProject) },
        "d-github" => Case { ticked: picked, ..of(Step::GithubAdds) },
        "b-one" => Case { own: vec![github("northwind/signals", MANAGED)], ..of(Step::Project) },
        "b-folder" => Case {
            own: vec![
                github("northwind/signals", MANAGED),
                folder("field-notes", "~/code/field-notes · Not in git yet"),
            ],
            ..of(Step::Project)
        },
        "b-new" => Case { name: "northwind-android", ..of(Step::New) },
        "b-three" => Case {
            name: "Northwind",
            own: vec![
                github("northwind/ledger", "~/code/ledger"),
                github("northwind/signals", "~/code/signals"),
                folder("northwind-ios", "~/code/northwind-ios"),
            ],
            ..of(Step::Project)
        },
        "i-open" => Case { pictures: Pictures::Owner, ..of(Step::InPlace) },
        "i-one" => Case { pictures: Pictures::Owner, ticked: picked, ..of(Step::InPlace) },
        "i-three" | "j-three" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: if built.starts_with("i-") { Pictures::Owner } else { Pictures::Initial },
            own: vec![
                folder("field-notes", "Not in git yet"),
                Own { icon: Lucide::FolderPlus, ..folder("northwind-android", "New") },
            ],
            ..of(Step::InPlace)
        },
        "i-states" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: Pictures::Owner,
            own: vec![
                github("northwind/ledger", "~/code/ledger"),
                folder("dotfiles", "~/code/dotfiles · no pull requests"),
                folder("field-notes", "~/code/field-notes · becomes a repository"),
                Own { icon: Lucide::FolderPlus, ..folder("northwind-android", "New in ~/code and on GitHub") },
                Own { icon: Lucide::FolderPlus, ..folder("scratchpad", "New in ~/code") },
            ],
            ..of(Step::InPlace)
        },
        "k-states" | "l-states" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: Pictures::Owner,
            made: if built.starts_with("k-") { look::on_boards::Made::Word } else { look::on_boards::Made::Corner },
            own: vec![
                github("northwind/ledger", "~/code/ledger"),
                folder("dotfiles", "~/code/dotfiles"),
                Own { new: true, ..folder("field-notes", "~/code/field-notes") },
                Own { new: true, ..github("ada_northwind/android", "~/code/android") },
                Own { new: true, ..folder("scratchpad", "~/code/scratchpad") },
            ],
            ..of(Step::InPlace)
        },
        "m-one" => Case {
            ticked: picked,
            pictures: Pictures::Owner,
            made: look::on_boards::Made::Word,
            ends: true,
            ..of(Step::InPlace)
        },
        "m-states" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: Pictures::Owner,
            made: look::on_boards::Made::Word,
            ends: true,
            own: vec![
                github("northwind/ledger", "~/code/ledger"),
                folder("dotfiles", "~/code/dotfiles"),
                Own { new: true, ..folder("field-notes", "~/code/field-notes") },
                Own { new: true, ..github("ada_northwind/android", "~/code/android") },
                Own { new: true, ..folder("scratchpad", "~/code/scratchpad") },
            ],
            ..of(Step::InPlace)
        },
        "n-one" => Case { ticked: picked, pictures: Pictures::Owner, plain: Some(false), ..of(Step::InPlace) },
        "n-states" | "o-states" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: Pictures::Owner,
            plain: Some(built.starts_with("o-")),
            own: vec![
                github("northwind/ledger", "~/code/ledger"),
                folder("dotfiles", "~/code/dotfiles"),
                Own { new: true, ..folder("field-notes", "~/code/field-notes") },
                Own { new: true, ..github("ada_northwind/android", "~/code/android") },
                Own { new: true, ..folder("scratchpad", "~/code/scratchpad") },
            ],
            ..of(Step::InPlace)
        },
        "p-states" => Case {
            name: "Northwind",
            ticked: picked,
            pictures: Pictures::Owner,
            plain: Some(false),
            over: true,
            // What's made first, then the folders, then what's cloned.
            own: vec![
                Own { new: true, ..github("ada_northwind/android", "~/code/android") },
                Own { new: true, ..folder("field-notes", "~/code/field-notes") },
                Own { new: true, ..folder("scratchpad", "~/code/scratchpad") },
                folder("dotfiles", "~/code/dotfiles"),
                github("northwind/ledger", "~/code/ledger"),
            ],
            ..of(Step::InPlace)
        },
        "g-open" => of(Step::InPlace),
        "g-one" => Case { ticked: picked, ..of(Step::InPlace) },
        "g-three" => Case {
            name: "Northwind",
            ticked: picked,
            own: vec![folder("field-notes", "Folder, not in git yet"), folder("northwind-android", "New repository")],
            ..of(Step::InPlace)
        },
        "h-open" => of(Step::Pick),
        "h-one" => Case { own: vec![github("northwind/signals", "")], ..of(Step::Summary) },
        "h-three" => Case {
            name: "Northwind",
            own: vec![
                github("northwind/signals", ""),
                folder("field-notes", "~/code/field-notes · Not in git yet"),
                Own {
                    icon: Lucide::FolderPlus,
                    name: "northwind-android",
                    detail: "New, in ~/code",
                    held: Held::Waiting,
                    new: false,
                },
            ],
            ..of(Step::Summary)
        },
        "f-open" | "f-states" => of(Step::Whole),
        "f-one" => Case { own: vec![github("northwind/signals", MANAGED)], ..of(Step::Whole) },
        "f-three" => Case {
            name: "Northwind",
            own: vec![
                github("northwind/signals", MANAGED),
                folder("field-notes", "~/code/field-notes · Not in git yet"),
                Own {
                    icon: Lucide::FolderPlus,
                    name: "northwind-android",
                    detail: "New, in ~/code and on GitHub",
                    held: Held::Waiting,
                    new: false,
                },
            ],
            ..of(Step::Whole)
        },
        "f-failed" => Case {
            name: "Northwind",
            failed: true,
            own: vec![
                Own { held: Held::Done, ..github("northwind/signals", "Cloned") },
                Own { held: Held::Failed, ..github("northwind/ledger", "ada_northwind can't read it any more") },
                Own { held: Held::Waiting, ..folder("field-notes", "~/code/field-notes · Not in git yet") },
            ],
            ..of(Step::Whole)
        },
        "f-new" => Case { name: "northwind-android", ..of(Step::NewStaged) },
        _ => of(Step::Project),
    }
}

/// Which dialog the settled layout is drawn as.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum View {
    /// Adding a project.
    Project,
    /// Adding a repository to a project there already, from its settings, so there's no name.
    Repository,
    /// Describing a new repository, which is made when the project is added.
    New,
}

/// A row the project holds that isn't from GitHub's list.
pub(super) struct Mine {
    /// Roundhouse makes it when the project is added.
    pub(super) made: bool,
    pub(super) name: &'static str,
    /// Its folder on this computer.
    pub(super) place: &'static str,
    /// Its repository is on GitHub, or will be.
    pub(super) linked: bool,
    /// It's a new repository, whose step can be opened again until the project is added.
    pub(super) edits: bool,
}

/// How a row stands once Add project is pressed.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Stands {
    Waiting,
    Working,
    Done,
    Failed(&'static str),
}

/// What's said at the end of GitHub's list.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tail {
    Nothing,
    ReadingMore,
    MoreFailed,
}

/// The layout the owner chose on 2026-12-11, pending a trial: the name, one box ticked in place with what's made
/// first, and a line under it for where clones go.
pub(super) struct Settled {
    pub(super) view: View,
    pub(super) name: &'static str,
    /// In the order they're shown: what's made, then folders used where they are.
    pub(super) mine: Vec<Mine>,
    pub(super) ticked: Vec<&'static str>,
    /// Made-up repositories after the ones the hub lists, for a list too long for the box.
    pub(super) more: &'static [&'static str],
    /// Adding was pressed.
    pub(super) pressed: bool,
    pub(super) stands: Vec<(&'static str, Stands)>,
    pub(super) tail: Tail,
    /// How the new repository's step asks about GitHub.
    pub(super) github: Github,
    /// How a row that couldn't be brought in says so.
    pub(super) failing: Failing,
    /// What takes out a row that isn't in GitHub's list.
    pub(super) removes: Removes,
    /// Rows that aren't in GitHub's list and were unticked, which stay listed under what's ticked.
    pub(super) out: &'static [&'static str],
    /// Whose account a new repository is made under on GitHub.
    pub(super) owner: &'static str,
    /// The new repository's step is open again from its row, to change it.
    pub(super) editing: bool,
    /// The folder everything Roundhouse clones or makes goes in, each in its own folder. `None` while Roundhouse
    /// manages them, where a new repository that isn't on GitHub says its own folder, since it's the only copy.
    pub(super) clones: Option<&'static str>,
    /// Where the hub's new workspaces run, which decides what the line under the box can truly say.
    pub(super) runs: Runs,
    /// The repositories a project holds already, in the box its settings open. Nothing takes one out yet, so each has
    /// a tick and no box.
    pub(super) held: &'static [&'static str],
    /// No folder was ever chosen on this hub, so a new repository that needs its own has none to start at, and its
    /// step asks for one.
    pub(super) unplaced: bool,
}

/// Where a hub's new workspaces run.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Runs {
    /// On the hub's own machine, the one provider it has.
    Here,
    /// On the hub's own machine and on a provider that doesn't share its filesystem, which clones what it runs.
    Both,
}

/// How the step that describes a new repository asks whether it's on GitHub too, whose, and who can see it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Github {
    /// One boxed row with a checkbox, and the rest said at its end. The owner found it unclear on 2026-12-11.
    Boxed,
    /// A checkbox that opens its own choices under it.
    Opens,
    /// The owner in front of the name, as GitHub's own form has it, and who can see it as a choice of its own. It
    /// asks for no folder, since it goes where the project's clones go, and says where that is.
    Owner,
    /// The same with Not on GitHub chosen where the owner is.
    Local,
    /// A quiet line with a mark that changes it, as the folder has.
    Quiet,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Failing {
    /// Why, under the row's name, which makes the row taller.
    Under,
    /// A mark at the row's end with a tooltip, and why on a line under the box.
    Line,
    /// A mark at the row's end with a tooltip, and why in a banner over the dialog.
    Banner,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Removes {
    /// Unticking its checkbox.
    Untick,
    /// A mark where its checkbox would be.
    Cross,
    /// A mark at its end while the pointer is over it, with a plain tick where its checkbox would be.
    End,
    /// A ticked box that's a cross while the pointer is over the row.
    BoxSwap,
    /// A plain tick that's a cross while the pointer is over the row.
    TickSwap,
}

impl Settled {
    pub(super) fn stands(&self, name: &str) -> Stands {
        self.stands.iter().find(|(row, _)| *row == name).map_or(Stands::Waiting, |(_, stands)| *stands)
    }

    /// The folders added where they are, which the one choice under the box doesn't place.
    pub(super) fn folders(&self) -> Vec<&'static str> {
        self.mine.iter().filter(|mine| !mine.edits).map(|mine| mine.name).collect()
    }

    /// Whether the new repository's step has to ask for a folder: it isn't on GitHub, so it's the only copy and
    /// needs its own, and nothing says where yet.
    pub(super) fn asks_for_a_folder(&self) -> bool {
        self.unplaced && self.github == Github::Local && self.clones.is_none()
    }

    pub(super) fn failed(&self) -> bool {
        self.stands.iter().any(|(_, stands)| matches!(stands, Stands::Failed(_)))
    }

    /// What the name's field says while nothing is typed.
    pub(super) fn placeholder(&self) -> &'static str {
        if self.view == View::New {
            return "Repository name";
        }
        let first = self.mine.first().map(|mine| mine.name).or_else(|| self.ticked.first().copied());
        first.map_or("Project name", |first| first.rsplit('/').next().unwrap_or(first))
    }
}

pub(super) const MORE: &[&str] = &[
    "northwind/atlas",
    "northwind/billing",
    "northwind/docs",
    "northwind/infra",
    "northwind/mobile",
    "northwind/web",
    "railway-club/points",
    "railway-club/rolling-stock",
    "railway-club/tracks",
    "ada/garden",
    "ada/recipes",
    "ada/typefaces",
];

fn every_kind() -> Vec<Mine> {
    vec![
        Mine { made: true, edits: true, name: "ada_northwind/android", place: "~/code/android", linked: true },
        Mine { made: true, edits: true, name: "field-notes", place: "~/code/field-notes", linked: false },
        Mine { made: true, edits: true, name: "scratchpad", place: "~/code/scratchpad", linked: false },
        Mine { made: false, edits: false, name: "dotfiles", place: "~/code/dotfiles", linked: false },
        Mine { made: false, edits: false, name: "northwind/ledger", place: "~/code/ledger", linked: true },
    ]
}

/// Whether this is the build the owner tries out in the app, where the settled design's clicks work.
pub(super) fn trial() -> bool {
    std::env::var("ROUNDHOUSE_BUILT").is_ok_and(|built| built == "s-trial")
}

pub(super) fn settled() -> Option<Settled> {
    let built = std::env::var("ROUNDHOUSE_BUILT").unwrap_or_default();
    let built = built.strip_prefix("s-")?;
    let picked: &[&str] = &["northwind/signals"];
    let plain = Settled {
        view: View::Project,
        name: "",
        mine: Vec::new(),
        ticked: Vec::new(),
        more: &[],
        pressed: false,
        stands: Vec::new(),
        tail: Tail::Nothing,
        github: Github::Boxed,
        failing: Failing::Under,
        removes: Removes::Untick,
        out: &[],
        owner: "ada_northwind",
        editing: false,
        clones: None,
        runs: Runs::Here,
        unplaced: false,
        held: &[],
    };
    let ledger = || Mine { made: false, edits: false, name: "northwind/ledger", place: "~/code/ledger", linked: true };
    let dotfiles = || Mine { made: false, edits: false, name: "dotfiles", place: "~/code/dotfiles", linked: false };
    Some(match built {
        "one" | "remote" => Settled { ticked: picked.to_vec(), ..plain },
        "all" => Settled { name: "Northwind", mine: every_kind(), ticked: picked.to_vec(), ..plain },
        "long" => Settled { ticked: picked.to_vec(), mine: vec![dotfiles()], more: MORE, ..plain },
        "end" => {
            Settled { ticked: picked.to_vec(), mine: vec![dotfiles()], more: MORE, tail: Tail::ReadingMore, ..plain }
        }
        "end-failed" => {
            Settled { ticked: picked.to_vec(), mine: vec![dotfiles()], more: MORE, tail: Tail::MoreFailed, ..plain }
        }
        "search" => Settled {
            name: "Northwind",
            ticked: picked.to_vec(),
            mine: vec![
                Mine { made: true, edits: true, name: "scratchpad", place: "~/code/scratchpad", linked: false },
                dotfiles(),
            ],
            ..plain
        },
        "working" => Settled {
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            pressed: true,
            stands: vec![
                ("dotfiles", Stands::Done),
                ("northwind/ledger", Stands::Done),
                ("northwind/signals", Stands::Done),
                ("ada_northwind/android", Stands::Done),
                ("field-notes", Stands::Working),
                ("scratchpad", Stands::Waiting),
            ],
            ..plain
        },
        "failed" => Settled {
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            stands: vec![
                ("ada_northwind/android", Stands::Failed("ada_northwind already has a repository called android.")),
                ("field-notes", Stands::Done),
                ("scratchpad", Stands::Done),
                ("dotfiles", Stands::Done),
                ("northwind/ledger", Stands::Done),
                ("northwind/signals", Stands::Done),
            ],
            ..plain
        },
        "failed-line" => Settled {
            failing: Failing::Line,
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            stands: vec![
                ("ada_northwind/android", Stands::Failed("ada_northwind already has a repository called android.")),
                ("field-notes", Stands::Done),
                ("scratchpad", Stands::Done),
                ("dotfiles", Stands::Done),
                ("northwind/ledger", Stands::Done),
                ("northwind/signals", Stands::Done),
            ],
            ..plain
        },
        "failed-two" => Settled {
            failing: Failing::Line,
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            stands: vec![
                ("ada_northwind/android", Stands::Failed("ada_northwind already has a repository called android.")),
                ("field-notes", Stands::Done),
                ("scratchpad", Stands::Done),
                ("dotfiles", Stands::Done),
                ("northwind/ledger", Stands::Done),
                ("northwind/signals", Stands::Failed("ada_northwind can't read northwind/signals any more.")),
            ],
            // A clone fails as the project is added only when it's made in a folder then.
            clones: Some("~/code"),
            ..plain
        },
        "failed-banner" => Settled {
            failing: Failing::Banner,
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            stands: vec![
                ("ada_northwind/android", Stands::Failed("ada_northwind already has a repository called android.")),
                ("field-notes", Stands::Done),
                ("scratchpad", Stands::Done),
                ("dotfiles", Stands::Done),
                ("northwind/ledger", Stands::Done),
                ("northwind/signals", Stands::Done),
            ],
            ..plain
        },
        "new" => Settled { view: View::New, name: "android", ..plain },
        "new-opens" => Settled { view: View::New, name: "android", github: Github::Opens, ..plain },
        "new-owner" => Settled { view: View::New, name: "android", github: Github::Owner, ..plain },
        "new-org" => Settled { view: View::New, name: "android", github: Github::Owner, owner: "northwind", ..plain },
        "new-owner-folder" => {
            Settled { view: View::New, name: "android", github: Github::Owner, clones: Some("~/code"), ..plain }
        }
        "new-local-folder" => {
            Settled { view: View::New, name: "android", github: Github::Local, clones: Some("~/code"), ..plain }
        }
        "rows-folder" => Settled {
            name: "Northwind",
            mine: vec![
                Mine { made: true, edits: true, name: "ada_northwind/android", place: "~/code/android", linked: true },
                Mine { made: true, edits: true, name: "field-notes", place: "~/code/field-notes", linked: false },
                Mine { made: false, edits: false, name: "dotfiles", place: "~/code/dotfiles", linked: false },
            ],
            ticked: picked.to_vec(),
            removes: Removes::BoxSwap,
            clones: Some("~/code"),
            ..plain
        },
        "own-only" => Settled { mine: vec![dotfiles()], ..plain },
        "both-unlinked" => {
            Settled { mine: vec![dotfiles(), ledger()], ticked: picked.to_vec(), runs: Runs::Both, ..plain }
        }
        "new-local-both" => {
            Settled { view: View::New, name: "android", github: Github::Local, runs: Runs::Both, ..plain }
        }
        "both" => Settled { ticked: picked.to_vec(), runs: Runs::Both, ..plain },
        "own-two" => Settled {
            mine: vec![
                dotfiles(),
                Mine { made: false, edits: false, name: "northwind/ledger", place: "~/code/ledger", linked: true },
            ],
            ..plain
        },
        "rows-follows" => Settled {
            name: "Northwind",
            mine: vec![
                Mine {
                    made: true,
                    edits: true,
                    name: "ada_northwind/android",
                    place: "Managed by Roundhouse",
                    linked: true,
                },
                Mine { made: true, edits: true, name: "field-notes", place: "~/code/field-notes", linked: false },
                Mine { made: false, edits: false, name: "dotfiles", place: "~/code/dotfiles", linked: false },
            ],
            ticked: picked.to_vec(),
            removes: Removes::BoxSwap,
            ..plain
        },
        "new-local" => Settled { view: View::New, name: "android", github: Github::Local, ..plain },
        "new-local-first" => {
            Settled { view: View::New, name: "android", github: Github::Local, unplaced: true, ..plain }
        }
        "new-edit" => Settled { view: View::New, name: "android", github: Github::Owner, editing: true, ..plain },
        "rows-box" => Settled {
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            removes: Removes::BoxSwap,
            ..plain
        },
        "rows-tick" => Settled {
            name: "Northwind",
            mine: every_kind(),
            ticked: picked.to_vec(),
            removes: Removes::TickSwap,
            ..plain
        },
        "new-quiet" => Settled { view: View::New, name: "android", github: Github::Quiet, ..plain },
        "rows-kept" => {
            Settled { name: "Northwind", mine: every_kind(), ticked: picked.to_vec(), out: &["scratchpad"], ..plain }
        }
        "rows-cross" => {
            Settled { name: "Northwind", mine: every_kind(), ticked: picked.to_vec(), removes: Removes::Cross, ..plain }
        }
        "rows-end" => {
            Settled { name: "Northwind", mine: every_kind(), ticked: picked.to_vec(), removes: Removes::End, ..plain }
        }
        // The project holds dotfiles and northwind/ledger already, and northwind/signals is being added.
        "add" => Settled {
            view: View::Repository,
            mine: vec![dotfiles()],
            ticked: vec!["northwind/ledger", "northwind/signals", "ada/badges"],
            removes: Removes::BoxSwap,
            held: &["dotfiles", "northwind/ledger", "northwind/signals"],
            ..plain
        },
        _ => plain,
    })
}
