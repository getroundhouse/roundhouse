#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Image, ImageFormat, point, px};

use super::{Phone, id_of};

impl Phone {
    pub(super) fn paste_screenshot(&mut self) {
        self.tap("composer");
        let bytes = std::fs::read("../../docs/spec/screens/phone/chat.png").unwrap();
        self.cx.update(|cx| cx.write_to_clipboard(Image::from_bytes(ImageFormat::Png, bytes).into()));
        self.press_long(id_of("composer"), "Paste");
        self.tap("Paste");
        self.wait_for(&id_of("composer-attachments"));
        // On the Mac the kit shows the phone's remove button only under the pointer.
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let tile = window.find("composer-attachments").bounds().origin + point(px(24.0), px(24.0));
                window.simulate_mouse_move(tile, cx);
            })
            .unwrap();
    }
}
