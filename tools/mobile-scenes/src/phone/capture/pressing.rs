use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    ElementId, GestureTuning, Image, ImageFormat, InputEvent as _, Pixels, Point, TouchEvent, TouchId, TouchPhase,
};

use super::phone::{MENU, Phone, id_of};
use crate::phone::screens::Step;

impl Phone {
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn browse_outline(&mut self, latest: bool) {
        let id = id_of("outline");
        let mut at = self.hold(id.clone());
        if latest {
            let rail = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds()).unwrap();
            at.y = rail.bottom() + gpui_kit::px(52.0);
            self.touch(TouchPhase::Moved, at);
        }
        self.wait_for(&id_of("outline-list"));
    }

    pub(super) fn press_long(&mut self, id: ElementId) {
        let at = self.hold(id);
        self.wait_for(&id_of(MENU));
        self.touch(TouchPhase::Ended, at);
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn paste_screenshot(&mut self, caption: &'static str) {
        let chat = self.settle();
        assert!(chat.settled, "the chat kept changing before the screenshot");
        let mut png = std::io::Cursor::new(Vec::new());
        chat.image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        self.tap("composer");
        self.cx.update(|cx| cx.write_to_clipboard(Image::from_bytes(ImageFormat::Png, png.into_inner()).into()));
        // The text field opens its edit menu when the finger lifts.
        let at = self.hold(id_of("composer"));
        self.frame();
        self.touch(TouchPhase::Ended, at);
        self.tap("Paste");
        self.step(&Step::Type(caption));
        self.wait_for(&id_of("composer-attachments"));
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn hold(&mut self, id: ElementId) -> Point<Pixels> {
        self.wait_for(&id);
        let at = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds().center()).unwrap();
        self.touch(TouchPhase::Started, at);
        // The app's clock is the test's, which moves only when it's told to.
        self.cx.advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
        at
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn touch(&mut self, phase: TouchPhase, at: Point<Pixels>) {
        let touch = TouchEvent { id: TouchId(1), phase, position: at, predicted_position: None, force: None };
        self.cx
            .update_window(self.handle, |_, window, cx| window.dispatch_event(touch.to_platform_input(), cx))
            .unwrap();
    }
}
