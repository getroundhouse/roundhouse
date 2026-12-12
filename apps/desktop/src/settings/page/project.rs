//! The design build's page for a project, with made-up choices: its name and its repositories. Other work adds what
//! else a project has, such as its MCP servers.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, px,
};

use super::account_row::{self, COLUMN_WIDTH, Columns, Picture, Row};
use super::field::setting_field;
use super::lists::{heading, list};
use super::{Body, Page, PageId, Within};
use crate::design_cast;

const COLUMNS: Columns = Columns { how: px(230.0), detail: px(40.0) };

pub(super) fn pages() -> Vec<Page> {
    let draw = |several: bool| -> Box<dyn Fn(&Within) -> AnyElement> {
        Box::new(move |_: &Within| ProjectPage { several }.into_any_element())
    };
    vec![
        Page {
            id: PageId::Project,
            name: "Northwind",
            icon: Lucide::Folder,
            body: Body::Own { about: "", draw: draw(true) },
        },
        Page {
            id: PageId::OtherProject,
            name: "signal-box",
            icon: Lucide::Folder,
            body: Body::Own { about: "", draw: draw(false) },
        },
    ]
}

#[derive(IntoElement)]
struct ProjectPage {
    several: bool,
}

fn row(picture: Lucide, name: &str, how: &str, window: &Window, cx: &App) -> AnyElement {
    let shown = Row {
        id: SharedString::from(format!("project-row-{name}")),
        picture: Picture::Mark(picture),
        name: name.to_owned(),
        dim: false,
        default: false,
        how: Some(how.to_owned().into()),
        detail: None,
        // Taking a repository out of its project isn't designed, so a row has no menu yet.
        menu: None,
        card: None,
        under: Vec::new(),
    };
    account_row::row(shown, COLUMNS, window, cx)
}

impl RenderOnce for ProjectPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = if self.several { "Northwind" } else { "signal-box" };
        let input = window.use_keyed_state(
            if self.several { "project-name-several" } else { "project-name-one" },
            cx,
            |window, cx| InputState::new(window, cx).default_value(name),
        );
        let named = v_flex()
            .child(heading("Name", None, "What the sidebar calls the project.", None, window, cx))
            .child(div().max_w(px(320.0)).child(setting_field("Name", "project-name", &input)));

        let repositories: Vec<AnyElement> = if self.several {
            design_cast::REPOSITORIES
                .into_iter()
                .map(|(picture, name, _, kept)| row(picture, name, kept, window, cx))
                .collect()
        } else {
            vec![row(Lucide::Folder, "signal-box", "/src/signal-box", window, cx)]
        };
        let says = if self.several {
            "Each workspace works in one of these, chosen as it's made."
        } else {
            "Where the project's files are kept. Add another to work on them together."
        };
        let manage = look::button(
            "project-manage-repositories",
            look::ButtonKind::Outlined,
            look::ControlSize::Regular,
            "Manage repositories",
        );
        let repositories = v_flex()
            .child(heading("Repositories", None, says, Some(manage.into_any_element()), window, cx))
            .child(list(cx).children(repositories));

        v_flex()
            .w_full()
            .max_w(COLUMN_WIDTH)
            .pb(look::Space::Large)
            .gap(look::Space::XXLarge)
            .child(named)
            .child(repositories)
    }
}
