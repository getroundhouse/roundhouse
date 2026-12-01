//! Made from the entries each time it opens, since Windows' menu can't change while it's open.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MENU_ITEM_FLAGS, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    PostMessageW, SetForegroundWindow, SetMenuDefaultItem, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_NULL,
};

use super::super::super::entries::{Choice, Entry};

pub(super) fn choose(entries: &[Entry], window: HWND, at: POINT) -> Option<Choice> {
    let menu = Menu::of(entries)?;
    // SAFETY: the menu is open until it's dropped, after this, and the window is the item's, open while it runs.
    let chosen = unsafe {
        // In front, or the menu doesn't close on a click away, as `TrackPopupMenu`'s documentation says.
        SetForegroundWindow(window);
        let chosen =
            TrackPopupMenu(menu.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, 0, window, ptr::null());
        // So the next click on the icon opens the menu again, as the same documentation says.
        PostMessageW(window, WM_NULL, 0, 0);
        chosen
    };
    usize::try_from(chosen).ok().and_then(choice)
}

struct Menu(HMENU);

impl Menu {
    /// Open Roundhouse is in bold, since it's what a click on the icon does. `None` if Windows couldn't make one.
    fn of(entries: &[Entry]) -> Option<Self> {
        // SAFETY: takes nothing, and returns a new menu, or null.
        let menu = Self(unsafe { CreatePopupMenu() });
        if menu.0.is_null() {
            return None;
        }
        for entry in entries {
            match entry {
                Entry::Line => menu.append(MF_SEPARATOR, 0, ""),
                Entry::Says(text) => menu.append(MF_STRING | MF_GRAYED, 0, text),
                Entry::Does(choice, name) => menu.append(MF_STRING, id(*choice), name),
            }
        }
        if let Ok(open) = u32::try_from(id(Choice::Open)) {
            // SAFETY: the menu is this one's, and the entry is named by its id, as `0` says.
            unsafe { SetMenuDefaultItem(menu.0, open, 0) };
        }
        Some(menu)
    }

    fn append(&self, flags: MENU_ITEM_FLAGS, id: usize, text: &str) {
        // A single `&` in an entry's text underlines the letter after it, so each is doubled to show as itself.
        let text: Vec<u16> = text.replace('&', "&&").encode_utf16().chain([0]).collect();
        // SAFETY: the menu is this one's, and the text ends in a 0, which outlives the call, which copies it.
        unsafe { AppendMenuW(self.0, flags, id, text.as_ptr()) };
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu is this one's, and nothing uses it after this.
        unsafe { DestroyMenu(self.0) };
    }
}

/// Never `0`, which `TrackPopupMenu` says when nothing is chosen.
fn id(choice: Choice) -> usize {
    choice.tag().unsigned_abs()
}

fn choice(id: usize) -> Option<Choice> {
    Choice::from_tag(isize::try_from(id).ok()?)
}
