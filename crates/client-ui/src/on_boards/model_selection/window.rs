use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::{Space, Type, Typeset as _};

use super::choices::View;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelLayout {
    Normal,
    Five,
    FiveApplied,
    Long,
    Three,
    AtFast,
    AtUltra,
    PointLevel,
    PointModel,
    OverOpus,
    OpenOpus,
    Starter,
    Picker,
    Levels(super::names::LevelStudy),
    BrowseSix,
    Compact,
    Alternative,
    Catalog(super::catalog::CatalogStudy),
    QuickApplied,
    QuickOnce,
    Unranked,
    Applied,
    SendIdle,
    SendHint,
    OpenSend,
    MenuNormal,
    SendMenu,
    MenuFast,
    MenuStrong,
    Picked,
    Strong,
    Fast,
    Both,
    LongDraft,
    LongDraftBoth,
    SteeringOnce,
    QueuePreview,
    Queued(super::queue::QueueStudy),
    FollowUp,
    Missing,
}

#[derive(Clone, Copy)]
pub enum ModelScene {
    Dialog(ModelLayout),
    Workspace(ModelLayout),
    Chat(ModelLayout),
    Popover(ModelLayout),
    Composer(ModelLayout),
    Controls(ModelLayout),
    Settings(ModelSettings),
    Page(ModelSettings),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelSettings {
    StartRow,
    StartRowMenu,
    ModelMenu,
    Reordered,
    Unavailable,
    Restore,
    Saved,
    Updated,
    Applied,
    Crowded,
    Solo,
    Speed,
    SpeedFast,
    FasterOnly,
    Add,
    Move,
    Organize,
    Insert,
    Remove,
    Narrow,
    NarrowLevel,
}

/// Holds the unchanged part of the gallery window underneath the option.
#[derive(IntoElement)]
pub struct ModelWindow {
    scene: ModelScene,
    gallery: Vec<AnyElement>,
}

pub fn model_selection(scene: ModelScene) -> ModelWindow {
    ModelWindow { scene, gallery: Vec::new() }
}

impl ParentElement for ModelWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.gallery.extend(children);
    }
}

impl ModelScene {
    fn narrow_picker(self) -> bool {
        match self {
            Self::Chat(_) | Self::Composer(_) => true,
            Self::Popover(layout) => layout.narrow_picker(),
            Self::Dialog(_) | Self::Workspace(_) | Self::Controls(_) | Self::Settings(_) | Self::Page(_) => false,
        }
    }
}

impl RenderOnce for ModelWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = look::colors(cx);
        let ui = View { window, cx, narrow_picker: self.scene.narrow_picker() };
        let image = div().flex_none().overflow_hidden().children(self.gallery);
        let canvas = div().relative().bg(c.pane).text_color(c.text).typeset(Type::Body, window);
        match self.scene {
            ModelScene::Dialog(layout) => {
                let caption = image.w(px(720.0)).h(px(184.0));
                let opening = ui.workspace_menu(layout);
                let foot = ui.footer(layout, false);
                canvas
                    .w(px(752.0))
                    .p(Space::Large)
                    .child(v_flex().child(caption).child(foot))
                    .children(opening.map(|m| h_flex().pt(Space::XSmall).child(m)))
            }
            ModelScene::Workspace(layout) => {
                // The gallery's dialog starts at (300, 86) and is 720 points wide.
                let body = v_flex()
                    .absolute()
                    .top(px(268.0))
                    .left(px(300.0))
                    .w(px(720.0))
                    .h(px(136.0))
                    .justify_end()
                    .child(ui.footer(layout, false));
                let menu = ui
                    .workspace_menu(layout)
                    .map(|m| div().absolute().top(px(408.0)).left(px(300.0)).w(px(720.0)).child(m));
                canvas.w(px(1320.0)).h(px(860.0)).overflow_hidden().child(image).child(body).children(menu)
            }
            ModelScene::Controls(layout) => canvas
                .w(px(510.0))
                .p(Space::Large)
                .child(ui.panel().overflow_hidden().border_color(c.control_edge).child(ui.footer(layout, true))),
            ModelScene::Composer(layout) => ui.composer_frame(canvas, layout, layout.composer_width()),
            ModelScene::Popover(layout @ ModelLayout::Levels(_)) if !ui.narrow_picker => {
                ui.composer_frame(canvas, layout, 720.0)
            }
            ModelScene::Popover(layout) => ui.composer_frame(canvas, layout, ui.picker_width()),
            ModelScene::Chat(layout) => {
                // The narrow workspace has a 290-point sidebar. The composer has 16 points on either side.
                let controls = v_flex()
                    .absolute()
                    .right(Space::Large)
                    .bottom(Space::Large)
                    .w(px(478.0))
                    .child(ui.chat(layout, 478.0));
                canvas.w(px(800.0)).h(px(860.0)).overflow_hidden().child(image).child(controls)
            }
            ModelScene::Settings(layout) => {
                let content = h_flex()
                    .w(px(1170.0))
                    .h(px(860.0))
                    .items_start()
                    .child(image.w(px(290.0)).h_full())
                    .child(ui.settings(layout));
                canvas.child(content)
            }
            ModelScene::Page(layout) => canvas.child(ui.settings(layout)),
        }
    }
}

impl ModelLayout {
    fn composer_width(self) -> f32 {
        if self == Self::Queued(super::queue::QueueStudy::Wide) { 896.0 } else { 478.0 }
    }
}

impl View<'_> {
    fn composer_frame(&self, canvas: Div, layout: ModelLayout, width: f32) -> Div {
        canvas.w(px(width) + Space::Large.size() * 2.0).p(Space::Large).child(self.chat(layout, width))
    }
}
