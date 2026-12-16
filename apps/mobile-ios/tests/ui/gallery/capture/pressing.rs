#![cfg(test)]

use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    ElementId, GestureTuning, Image, ImageFormat, InputEvent as _, Pixels, Point, TouchEvent, TouchId, TouchPhase,
    point, px,
};

use super::phone::{MENU, Phone, id_of};
use crate::gallery::screens::Step;

impl Phone {
    pub(super) fn press_long(&mut self, id: ElementId) {
        let at = self.hold(id);
        self.wait_for(&id_of(MENU));
        self.touch(TouchPhase::Ended, at);
    }

    pub(super) fn paste_screenshot(&mut self, caption: &'static str) {
        self.tap("composer");
        let bytes = std::fs::read("../../docs/spec/screens/phone/chat.png").unwrap();
        self.cx.update(|cx| cx.write_to_clipboard(Image::from_bytes(ImageFormat::Png, bytes).into()));
        // The text field opens its edit menu when the finger lifts.
        let at = self.hold(id_of("composer"));
        self.frame();
        self.touch(TouchPhase::Ended, at);
        self.tap("Paste");
        self.step(&Step::Type(caption));
        self.wait_for(&id_of("composer-attachments"));
        // On the Mac the kit shows the phone's remove button only under the pointer.
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let tile = window.find("composer-attachments").bounds().origin + point(px(24.0), px(24.0));
                window.simulate_mouse_move(tile, cx);
            })
            .unwrap();
    }

    fn hold(&mut self, id: ElementId) -> Point<Pixels> {
        self.wait_for(&id);
        let at = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds().center()).unwrap();
        self.touch(TouchPhase::Started, at);
        // The app's clock is the test's, which moves only when it's told to.
        self.cx.advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
        at
    }

    fn touch(&mut self, phase: TouchPhase, at: Point<Pixels>) {
        let touch = TouchEvent { id: TouchId(1), phase, position: at, predicted_position: None, force: None };
        self.cx
            .update_window(self.handle, |_, window, cx| window.dispatch_event(touch.to_platform_input(), cx))
            .unwrap();
    }
}
