//! The item in Windows' system tray: the app's icon in the notification area, which `Shell_NotifyIconW` puts there,
//! with a hidden window of the app's own, which Windows tells what's done with the icon. A click on the icon, or Enter
//! on it, brings the window back, as Open Roundhouse does, and a right click, or the menu key, opens the menu, as the
//! owner decided on 2026-11-28, as Windows apps have it. Windows' menu can't change once it's open, so it opens once
//! this machine's hub's status has been read, as the item is told, or after [`READING_MS`]. Windows opens a second copy
//! of an app that's running, so the item's window is named for the hub's data directory, and a second copy on it has
//! this one bring its window back, in its place.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::ptr;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT, NINF_KEY,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GWLP_USERDATA,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowThreadProcessId, HICON, IDI_APPLICATION, IMAGE_ICON, KillTimer,
    LR_SHARED, LoadImageW, PostMessageW, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetTimer,
    SetWindowLongPtrW, WM_APP, WM_CONTEXTMENU, WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::super::super::entries::{Choice, Entry, Heard, Reading};
use super::super::icon_used;
use super::menu;

/// Whether the app has an item in the system's menu bar here.
pub(crate) const SHOWS: bool = true;

/// The setting's name, and what it says it does, which name the system tray, as Windows people call it.
pub(crate) const SETTING: &str = "Keep running in the system tray";
pub(crate) const SETTING_DOES: &str = "Closing the window or quitting leaves Roundhouse in the system tray, showing this computer's hub. Quit from there to quit.";

/// What Windows sends the item's window when something is done with the icon.
const ICON_USED: u32 = WM_APP + 1;
/// What the item sends its own window to open the menu, once there's something to show in it, so the menu's loop,
/// which waits for a choice, runs as the window's message rather than while the app is updating what the item shows.
const OPEN_MENU: u32 = WM_APP + 2;
/// What Windows tells of Enter or Space on the icon, once Tab or Windows-B has reached it.
const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;
/// What a second copy of the app sends the item's window to have its window brought back.
const BRING_BACK: u32 = WM_APP + 3;
/// The timer that opens the menu while the hub's status is still being read.
const READING_TIMER: usize = 1;
/// How long a right click waits for this machine's hub's status before the menu opens without it. A hub answers in a
/// few milliseconds, so the wait is only seen with one that doesn't answer, and is short enough not to look broken.
const READING_MS: u32 = 500;
/// The icon's number among the window's icons, which has only the one.
const ICON_ID: u32 = 1;
/// The app's icon's number among the program's resources, as `build/app_icon.rs` puts it there.
const APP_ICON: usize = 1;
/// What the item's window's class is called, which no other program's window has.
const CLASS: &str = "RoundhouseTrayItem";

/// What the item's window knows, which its window procedure reads.
struct Tray {
    heard: flume::Sender<Heard>,
    /// What the menu lists when it next opens.
    entries: RefCell<Vec<Entry>>,
    /// Where the menu was asked for, on the screen, while it waits for the hub's status to open there.
    waiting: Cell<Option<POINT>>,
    icon: HICON,
    /// What Windows sends every top-level window once the taskbar has started again, as after Explorer has, when the
    /// icon has to be put there again.
    taskbar_started: u32,
}

/// The item, which leaves the tray as it's dropped.
pub(in super::super::super) struct Item {
    window: HWND,
    tray: Rc<Tray>,
}

impl Item {
    /// Puts the item in the tray, which tells `heard` of its menu opening, of each entry chosen, and of a second copy
    /// of the app opened on the hub in `data_dir`. `None` if Windows couldn't make its window. With no taskbar to put
    /// it on yet, it goes there once there's one.
    pub(in super::super::super) fn add(heard: flume::Sender<Heard>, data_dir: &Path) -> Option<Self> {
        let class = wide(CLASS);
        // SAFETY: null asks for the program's own module, which is loaded while it runs.
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        let registered = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>().try_into().unwrap_or_default(),
            lpfnWndProc: Some(listen),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a whole class, with its size, whose name ends in a 0 and outlives the call, which copies it, and whose
        // procedure is `listen`. The second time, as the setting is turned on again, it fails, and the class stays.
        unsafe { RegisterClassExW(&raw const registered) };
        let title = title(data_dir);
        // SAFETY: the class and title each end in a 0, and outlive the call. A window with no parent, menu or data,
        // which is never shown. It's a top-level window rather than one only for messages, since only a top-level
        // window is told when the taskbar starts again.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                module,
                ptr::null(),
            )
        };
        if window.is_null() {
            return None;
        }
        // SAFETY: the name ends in a 0, and outlives the call.
        let taskbar_started = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let waiting = Cell::new(None);
        let tray = Rc::new(Tray { heard, entries: RefCell::default(), waiting, icon: icon(module), taskbar_started });
        let pointer = Rc::as_ptr(&tray).expose_provenance().cast_signed();
        // SAFETY: the window is the item's. It keeps the tray's address until `drop` clears it, before the item lets
        // go of the tray.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, pointer) };
        tray.put_icon(window);
        Some(Self { window, tray })
    }

    /// Has the menu list `entries` when it next opens, and opens it now if it's waiting for the hub's status, which
    /// they show once `reading` is done.
    pub(in super::super::super) fn show(&self, entries: &[Entry], reading: Reading) {
        self.tray.entries.replace(entries.to_vec());
        if reading == Reading::Done && self.tray.waiting.get().is_some() {
            // SAFETY: the window is the item's, open while it is, and the message carries nothing.
            unsafe { PostMessageW(self.window, OPEN_MENU, 0, 0) };
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        let data = icon_data(self.window);
        // SAFETY: each takes the item's window, which nothing uses after this, and the icon's data. With the window's
        // tray address cleared first, its procedure no longer reaches the tray. One still running, as the menu's loop
        // does, holds a count of the tray of its own.
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            KillTimer(self.window, READING_TIMER);
            Shell_NotifyIconW(NIM_DELETE, &raw const data);
            DestroyWindow(self.window);
        }
    }
}

impl Tray {
    /// Puts the icon in the tray, with "Roundhouse" when the pointer rests on it, and has Windows tell the item's
    /// window what's done with it as Windows' later versions do, with a click as `NIN_SELECT`, a right click as
    /// `WM_CONTEXTMENU`, and where on the screen in `WPARAM`. With no taskbar, it fails, until the taskbar starts.
    fn put_icon(&self, window: HWND) {
        let mut data = icon_data(window);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = ICON_USED;
        data.hIcon = self.icon;
        for (tip, unit) in data.szTip.iter_mut().zip("Roundhouse".encode_utf16()) {
            *tip = unit;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: each takes the whole of the icon's data, with its size, for the item's window.
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &raw const data);
            Shell_NotifyIconW(NIM_SETVERSION, &raw const data);
        }
    }

    /// Brings the window back for a click or Enter on the icon, and opens the menu for a right click or the menu key.
    fn icon_used(&self, window: HWND, wparam: WPARAM, lparam: LPARAM) {
        match icon_used::what(lparam) {
            // Nobody hears only once the app is going.
            NIN_SELECT | KEY_SELECT => {
                let _ = self.heard.send(Heard::Chose(Choice::Open));
            }
            WM_CONTEXTMENU => {
                let (x, y) = icon_used::at(wparam);
                self.ask_for_menu(window, POINT { x, y });
            }
            _ => {}
        }
    }

    /// Has the app read the hub's status, and opens the menu at `at` once it has, as the item is told, or once
    /// [`READING_MS`] has gone by.
    fn ask_for_menu(&self, window: HWND, at: POINT) {
        if self.waiting.replace(Some(at)).is_some() {
            return;
        }
        let _ = self.heard.send(Heard::Opening);
        // SAFETY: the window is the item's. With no procedure, the timer comes to it as `WM_TIMER`.
        unsafe { SetTimer(window, READING_TIMER, READING_MS, None) };
    }

    /// Opens the menu where it was asked for, if it's waiting to, with what the item shows now, and tells the app what
    /// was chosen in it, once it closes.
    fn open_menu(&self, window: HWND) {
        let Some(at) = self.waiting.take() else { return };
        // SAFETY: the window is the item's, and its timer may have gone already, which fails.
        unsafe { KillTimer(window, READING_TIMER) };
        // A copy, since the app may show the item more while the menu's loop runs.
        let entries = self.entries.borrow().clone();
        if let Some(choice) = menu::choose(&entries, window, at) {
            let _ = self.heard.send(Heard::Chose(choice));
        }
    }
}

/// What Windows tells the item's window: what's done with the icon, the menu to open, a second copy of the app opened,
/// the hub's status taking too long, and the taskbar starting again. Anything else, and anything once the item has gone, is left to Windows.
unsafe extern "system" fn listen(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(tray) = tray(window) else {
        // SAFETY: as Windows passed them.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        ICON_USED => tray.icon_used(window, wparam, lparam),
        OPEN_MENU => tray.open_menu(window),
        // Nobody hears only once the app is going.
        BRING_BACK => {
            let _ = tray.heard.send(Heard::Chose(Choice::Open));
        }
        WM_TIMER if wparam == READING_TIMER => tray.open_menu(window),
        _ if message == tray.taskbar_started => tray.put_icon(window),
        // SAFETY: as Windows passed them.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// The tray of the item whose window is `window`, or `None` once the item has gone. Counted as held, since the menu's
/// loop runs inside the window's procedure, where the app may drop the item, as it does when the setting is turned off.
fn tray(window: HWND) -> Option<Rc<Tray>> {
    // SAFETY: reads a value of the item's window, which says nothing if it has gone.
    let address = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) };
    let pointer: *const Tray = ptr::with_exposed_provenance(address.cast_unsigned());
    if pointer.is_null() {
        return None;
    }
    // SAFETY: a window's address that isn't null is the tray of the item that has it, from `Rc::as_ptr`. The item
    // clears it before it lets go of the tray, on this thread, which is the only one that reaches it, so the tray is
    // there, and this takes a count of its own.
    unsafe {
        Rc::increment_strong_count(pointer);
        Some(Rc::from_raw(pointer))
    }
}

/// The app's icon, at the size Windows draws an icon small, or Windows' own for an app where the program has none,
/// as a build for GNU's ABI doesn't. Shared, so Windows keeps it, and it's never destroyed.
fn icon(module: HMODULE) -> HICON {
    // SAFETY: each takes a constant.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    // SAFETY: a module of this program's and a resource's number, which `LoadImageW` takes in place of its name, or
    // no module and one of Windows' own icons.
    let load = |module, name| unsafe { LoadImageW(module, name, IMAGE_ICON, width, height, LR_SHARED) };
    let own = load(module, ptr::without_provenance(APP_ICON));
    if own.is_null() { load(ptr::null_mut(), IDI_APPLICATION) } else { own }
}

/// Has the copy of the app that keeps running in the tray on the hub in `data_dir` bring its window back, if one does,
/// and says whether it was asked, so this copy can quit in its place. Opened by the person, this copy may bring a
/// window in front, and lets that one do it instead.
pub(crate) fn bring_back_running(data_dir: &Path) -> bool {
    let (class, title) = (wide(CLASS), title(data_dir));
    // SAFETY: the class and title each end in a 0, and outlive the call.
    let window = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    if window.is_null() {
        return false;
    }
    let mut copy = 0;
    // SAFETY: each takes the other copy's window, which fails if it has gone since, and `copy` outlives the call.
    unsafe {
        GetWindowThreadProcessId(window, &raw mut copy);
        AllowSetForegroundWindow(copy);
        PostMessageW(window, BRING_BACK, 0, 0) != 0
    }
}

/// What the item's window is called, which names the hub's data directory, so a second copy of the app on it finds
/// this one, and a copy on another, such as a build from a checkout, doesn't.
fn title(data_dir: &Path) -> Vec<u16> {
    wide(&format!("Roundhouse {}", data_dir.display()))
}

/// What names the icon to Windows: the item's window and the icon's number.
fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>().try_into().unwrap_or_default(),
        hWnd: window,
        uID: ICON_ID,
        ..NOTIFYICONDATAW::default()
    }
}

/// `text` as Windows takes it, in UTF-16, ending in a 0.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
