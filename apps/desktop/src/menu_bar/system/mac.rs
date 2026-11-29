//! The item in a Mac's menu bar, which GPUI has no way to make, so it's `AppKit`'s status item: an icon whose menu
//! lists the entries it's given. `AppKit` tells what's done with it to an object of its own, which passes it on to the
//! app over a channel, since nothing `AppKit` calls can reach the app's state.

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AllocAnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBitmapImageRep, NSImage, NSMenu, NSMenuDelegate, NSMenuItem,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSSize, NSString};

use std::path::Path;

use gpui_kit::App;

use super::super::entries::{Choice, Entry, Heard, Reading};

/// Whether the app has an item in the system's menu bar here.
pub(crate) const SHOWS: bool = true;

/// The setting's name, and what it says it does, which name the menu bar.
pub(crate) const SETTING: &str = "Keep running in the menu bar";
pub(crate) const SETTING_DOES: &str = "Closing the window or quitting leaves Roundhouse in the menu bar, showing this Mac's hub. Quit from there to quit.";

/// The item's icon, the app icon's fan alone in black, which the gallery draws from the app icon's own drawing and
/// checks in `apps/desktop/icons/menu-bar/`: for one pixel to a point, and for two. Shown as a template, so the menu
/// bar draws it in its own colours, light or dark.
const ICON: [&[u8]; 2] = [
    include_bytes!("../../../icons/menu-bar/icon_16x16.png"),
    include_bytes!("../../../icons/menu-bar/icon_16x16@2x.png"),
];
/// How many points wide and tall the icon is.
const ICON_POINTS: f64 = 16.0;

define_class!(
    // SAFETY: NSObject has nothing a subclass must do, and `Listener` doesn't implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RoundhouseMenuBarListener"]
    #[ivars = flume::Sender<Heard>]
    struct Listener;

    impl Listener {
        #[unsafe(method(choose:))]
        fn choose(&self, entry: &NSMenuItem) {
            if let Some(choice) = Choice::from_tag(entry.tag()) {
                // Nobody hears only once the app is going.
                let _ = self.ivars().send(Heard::Chose(choice));
            }
        }
    }

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl NSMenuDelegate for Listener {
        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, _menu: &NSMenu) {
            let _ = self.ivars().send(Heard::Opening);
        }
    }
);

impl Listener {
    fn new(heard: flume::Sender<Heard>, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(heard);
        // SAFETY: NSObject's `init` takes nothing, and returns the object it was given, ready.
        unsafe { msg_send![super(this), init] }
    }
}

/// The item, which leaves the menu bar as it's dropped.
pub(in super::super) struct Item {
    status: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    /// Kept here, since the menu and its entries hold it only weakly.
    listener: Retained<Listener>,
    main: MainThreadMarker,
}

impl Item {
    /// Puts the item in the menu bar, which tells `heard` of its menu opening and of each entry chosen. `None` off the
    /// main thread, where `AppKit` can't be used, which the app's views never are. macOS finds a copy of the app that's
    /// running itself, so the item needs no name for its hub's data directory.
    pub(in super::super) fn add(heard: flume::Sender<Heard>, _data_dir: &Path) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let name = NSString::from_str("Roundhouse");
        if let Some(button) = item.button(main) {
            let image = icon();
            image.setAccessibilityDescription(Some(&name));
            button.setImage(Some(&image));
            button.setToolTip(Some(&name));
        }
        let menu = NSMenu::new(main);
        // So an entry that does nothing stays greyed out, and one that does something doesn't.
        menu.setAutoenablesItems(false);
        let listener = Listener::new(heard, main);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        item.setMenu(Some(&menu));
        Some(Self { status: item, menu, listener, main })
    }

    /// Has the menu list `entries`, in place of what it listed, which shows at once if it's open, so it shows them
    /// whether or not the hub's status has been read.
    pub(in super::super) fn show(&self, entries: &[Entry], _reading: Reading) {
        self.menu.removeAllItems();
        for entry in entries {
            self.menu.addItem(&self.entry(entry));
        }
    }

    fn entry(&self, entry: &Entry) -> Retained<NSMenuItem> {
        match entry {
            Entry::Line => NSMenuItem::separatorItem(self.main),
            Entry::Says(text) => {
                let said = titled(text, None, self.main);
                said.setEnabled(false);
                said
            }
            Entry::Does(choice, name) => {
                let does = titled(name, Some(sel!(choose:)), self.main);
                does.setTag(choice.tag());
                // SAFETY: the listener answers `choose:`, and outlives the entry, since this keeps it until the menu
                // has let go of its entries.
                unsafe { does.setTarget(Some(&self.listener)) };
                does
            }
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        self.menu.removeAllItems();
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}

/// The item's icon, with a drawing for each scale, as a template.
fn icon() -> Retained<NSImage> {
    let points = NSSize::new(ICON_POINTS, ICON_POINTS);
    let image = NSImage::initWithSize(NSImage::alloc(), points);
    for png in ICON {
        // Each is a PNG the gallery wrote, which `AppKit` reads.
        if let Some(drawing) = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(png)) {
            drawing.setSize(points);
            image.addRepresentation(&drawing);
        }
    }
    image.setTemplate(true);
    image
}

/// An entry named `title`, which sends `action` to its target when it's chosen, with no key.
fn titled(title: &str, action: Option<Sel>, main: MainThreadMarker) -> Retained<NSMenuItem> {
    let (title, no_key) = (NSString::from_str(title), NSString::from_str(""));
    // SAFETY: `action` is `choose:`, which the listener the entry is given answers, taking the entry, or none.
    unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(main), &title, action, &no_key) }
}

/// `false`, since macOS opens no second copy of an app that's running, and has the one that runs bring its window
/// back, as `on_reopen` hears.
pub(crate) fn bring_back_running(_data_dir: &Path) -> bool {
    false
}

/// How the window leaves for the menu bar and comes back, which `AppKit` does by hiding the app as a whole, on the
/// main thread, which is where the app's views run, so this always has it. `None` off it.
pub(in super::super) struct Hiding(Option<MainThreadMarker>);

impl Hiding {
    pub(in super::super) fn of(_cx: &mut App) -> Self {
        Self(MainThreadMarker::new())
    }

    /// Hides the window, and takes the app out of the Dock and the app switcher, as an app that lives in the menu bar
    /// is.
    pub(in super::super) fn leave(&self, _cx: &App) {
        let Some(main) = self.0 else { return };
        let app = NSApplication::sharedApplication(main);
        app.hide(None);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }

    /// Puts the app back in the Dock and the app switcher, and shows its window, which the app then brings in front.
    pub(in super::super) fn come_back(&self, _cx: &App) {
        let Some(main) = self.0 else { return };
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.unhide(None);
    }
}

#[cfg(test)]
mod tests {
    /// The menu bar picks the drawing for the display's scale, and colours a template as it does its own icons.
    #[test]
    fn the_icon_has_a_drawing_for_each_scale_and_is_a_template() {
        let icon = super::icon();

        let pixels: Vec<isize> = icon.representations().iter().map(|drawing| drawing.pixelsWide()).collect();
        assert_eq!(pixels, [16, 32]);
        assert!(icon.isTemplate());
    }
}
