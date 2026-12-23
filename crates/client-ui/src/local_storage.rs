//! Local's folder is chosen on the hub, including when Settings is open on a paired computer.
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, Entity, ParentElement as _, Styled as _, Window, div};
use look::{
    BadgeKind, BannerKind, Button, ButtonKind, ControlSize, Dialog, DialogWidth, FieldKind, IconSize, IconSizing as _,
    Space, Type, Typeset as _,
};

fn detail(words: impl Into<String>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(words.into())
}

pub fn action(id: &'static str, kind: ButtonKind, title: &'static str) -> Button {
    look::button(id, kind, ControlSize::Regular, title)
}

pub struct FolderRow {
    pub path: String,
    pub default: bool,
    pub change: Button,
    pub warning: Option<(String, Button)>,
}

impl FolderRow {
    pub fn draw(self, window: &Window, cx: &App) -> Div {
        let folder = h_flex()
            .gap(Space::Small)
            .min_w_0()
            .child(Icon::new(Lucide::Folder).sized(IconSize::Regular, window).text_color(look::colors(cx).text_muted))
            .child(div().min_w_0().child(self.path))
            .when(self.default, |d| d.child(look::badge(BadgeKind::Plain, "Default")));
        let title = v_flex()
            .gap(Space::XSmall)
            .flex_1()
            .min_w_0()
            .child(div().emphasis().child("Storage folder"))
            .child(detail("For new workspaces, managed clones and temporary files.", window, cx));
        let mut row = v_flex()
            .gap(Space::Medium)
            .pt(Space::Large)
            .child(title)
            .child(h_flex().justify_between().gap(Space::Large).child(folder).child(self.change));
        if let Some((message, retry)) = self.warning {
            row = row.child(look::banner(BannerKind::Warning).child(message).answer(retry));
        }
        row
    }
}

pub struct FolderForm<'a> {
    pub path: &'a Entity<InputState>,
    pub machine: &'a str,
    pub browse: Option<Button>,
    pub reset: Button,
    pub checking: bool,
    pub error: Option<String>,
}

impl FolderForm<'_> {
    pub fn dialog(self, window: &Window, cx: &App) -> Dialog {
        let label = format!("Folder on {}", self.machine);
        let field = look::field("storage-path", self.path, FieldKind::Boxed, ControlSize::Regular)
            .accessibility_label(label.clone())
            .grows()
            .off(self.checking);
        let input = h_flex().gap(Space::Small).child(field).children(self.browse);
        let mut form = v_flex().gap(Space::Small).child(label).child(input);
        if self.checking {
            form = form.child(detail(format!("Checking write access on {}…", self.machine), window, cx));
        } else if let Some(message) = self.error {
            form = form.child(look::banner(BannerKind::Error).id("storage-error").child(message));
        }
        look::dialog("Change storage folder")
            .width(DialogWidth::Wide)
            .lead("Local will use this folder for new workspaces, managed clones and temporary files.")
            .child(form)
            .child(detail("Existing workspaces and clones stay where they are.", window, cx))
            .start(self.reset)
            .closes(action("cancel-storage", ButtonKind::Quiet, "Cancel").off(self.checking))
            .confirms(action("save-storage", ButtonKind::Main, "Save").waiting(self.checking))
    }
}
