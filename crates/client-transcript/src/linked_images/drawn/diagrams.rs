use client_ui::references::Waiter;
use client_ui::{ImageFile, ImageMenu};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::Space;

use super::super::LinkedImages;
use super::super::loading::Ready;
use super::super::sources::Source;
use crate::diagrams::{NotDrawn, Palette};
use crate::images_that_open;
use crate::rows::failed_line;
use crate::texts::ClosedFence;

const NOT_DRAWN: &str = "Not drawn";
const NOT_DRAWN_LINE: &str = "diagram-not-drawn";

impl<W: Waiter> LinkedImages<W> {
    /// Nothing while it's drawn, or its code block with why under it, if it can't be drawn.
    pub(crate) fn diagram(&self, fence: &ClosedFence, waiter: W, window: &mut Window, cx: &mut App) -> AnyElement {
        let palette = Palette::of(cx);
        let ground = palette.pane;
        let source = Source::Diagram(fence.text().clone(), palette);
        let element = ElementId::Name(format!("diagram/{}", fence.at()).into());
        match self.lookup(&source, waiter, cx, Clone::clone) {
            Some(Ok(Ready::Image(picture))) => {
                let file = ImageFile::drawn("Diagram.png", picture.file.clone(), ground);
                let menu = ImageMenu::new(file).of_diagram(fence.text().to_string());
                images_that_open::whole(div().id(element), picture, menu, window)
            }
            Some(Err(why)) => as_code(fence, element, &why, window, cx),
            Some(Ok(Ready::Video { .. })) | None => div().into_any_element(),
        }
    }
}

/// Why it isn't drawn goes under it, on the line a failed call has, so a mistake isn't taken for code the agent meant
/// to show.
fn as_code(fence: &ClosedFence, element: ElementId, why: &NotDrawn, window: &mut Window, cx: &mut App) -> AnyElement {
    let drawn = fence.as_code(window, cx);
    let said = why.said();
    let label = if said.is_empty() { NOT_DRAWN.to_string() } else { format!("{NOT_DRAWN}: {said}") };
    let why = failed_line(NOT_DRAWN, &said, window, cx).id(NOT_DRAWN_LINE).role(Role::Label).aria_label(label);
    let why = why.mt(Space::XSmall).test_support();
    div().id(element).child(drawn).child(why).test_support().into_any_element()
}
