use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{CardKind, CardWidth, Region, Space, Type, Typeset as _};

// The widest label on the workspace card is "Runs on".
const LABEL: Pixels = px(56.0);
const COPY_NAME: &str = "copy-workspace-name";
const COPY_PATH: &str = "copy-workspace-path";

pub struct WorkspaceDetails {
    pub name: SharedString,
    pub path: Option<SharedString>,
    pub version: Option<SharedString>,
    pub moving_to: Option<SharedString>,
    pub runs_on: SharedString,
    pub ports: Option<SharedString>,
}

impl WorkspaceDetails {
    pub fn card(
        &self,
        warnings: impl IntoIterator<Item = AnyElement>,
        station: Option<look::Button>,
        window: &Window,
        cx: &App,
    ) -> look::Card {
        let mut card = look::card(CardKind::Over, CardWidth::Regular).region(Region::WorkspaceCard);
        for warning in warnings {
            card = card.child(warning).rule();
        }
        // Keep both tab stops visible when navigating by keyboard. Touch has no hover.
        let copy = |id: &'static str, value: SharedString, label| {
            if !window.last_input_was_keyboard()
                && let Some(button) = look::copy_button_shown_while_over(id, id, value.clone(), label, window, cx)
            {
                return button;
            }
            look::copy_button(id, value, label, window, cx)
        };
        let name = div().min_w_0().truncate().typeset_code(window, cx).emphasis().text_color(look::colors(cx).text);
        // A station label can use the rest of the row without moving Copy away from the name.
        let name = if station.is_some() { name.flex_none() } else { name };
        let name = row("Name", window, cx)
            .id("workspace-name-row")
            .group(COPY_NAME)
            .child(name.child(self.name.clone()))
            .child(copy(COPY_NAME, self.name.clone(), "Copy workspace name"))
            .children(station.map(|train| h_flex().flex_1().min_w_0().justify_end().child(train)))
            .test_support();
        let path = self.path.clone().map(|path| {
            let folder = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_start();
            row("Path", window, cx)
                .id("workspace-path-row")
                .group(COPY_PATH)
                .child(folder.typeset_code(window, cx).child(path.clone()))
                .child(copy(COPY_PATH, path, "Copy path"))
                .test_support()
        });
        card.child(v_flex().gap(Space::XSmall).child(name).children(path)).rule().child(self.runtime(window, cx))
    }

    fn runtime(&self, window: &Window, cx: &App) -> Div {
        // Read out each label and its value together.
        let fact = |label, said: String, value: Div| {
            row(label, window, cx)
                .items_start()
                .id(label)
                .role(Role::Label)
                .aria_label(said)
                .child(value.flex_1().min_w_0())
        };
        let version = self.version.clone().map(|version| {
            let moving = self.moving_to.as_ref().map(|to| {
                div()
                    .text_color(look::colors(cx).text_faint)
                    .child(format!("Moves to {to} once nothing in it is at work"))
            });
            let said = match &self.moving_to {
                Some(to) => format!("Version {version}, moves to {to} once nothing in it is at work"),
                None => format!("Version {version}"),
            };
            fact("Version", said, v_flex().child(version).children(moving))
        });
        let ports = self.ports.clone().map(|ports| fact("Ports", format!("Ports {ports}"), div().child(ports)));
        v_flex()
            .gap(Space::XSmall)
            .children(version)
            .child(fact("Runs on", format!("Runs on {}", self.runs_on), div().child(self.runs_on.clone())))
            .children(ports)
    }
}

fn row(label: &'static str, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(colors.text_muted)
        .child(div().flex_none().w(LABEL).text_color(colors.text_faint).child(label))
}
