//! What a right-click offers on an image, in a chat, in a draft, and once it's enlarged.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Hsla, Image, ImageFormat, IntoElement, ParentElement,
    SharedString, Styled, Task, Window,
};
use look::{Input, Menu, RightClickMenu, menu_row};

use crate::Choose;

/// An image as the file it came as.
#[derive(Clone)]
pub struct ImageFile {
    name: SharedString,
    image: Arc<Image>,
    ground: Option<Hsla>,
}

impl ImageFile {
    /// `name` is what a save offers to call it.
    pub fn new(name: impl Into<SharedString>, image: Arc<Image>) -> Self {
        Self { name: name.into(), image, ground: None }
    }

    /// One Roundhouse drew, in colours that only read on `ground`. It has no file of its own, so a save writes the PNG
    /// a copy does.
    pub fn drawn(name: impl Into<SharedString>, image: Arc<Image>, ground: Hsla) -> Self {
        Self { ground: Some(ground), ..Self::new(name, image) }
    }

    fn png(&self, cx: &App) -> Task<Result<Vec<u8>, String>> {
        let (image, ground, renderer) = (self.image.clone(), self.ground, cx.svg_renderer());
        cx.background_spawn(async move {
            image_view::png(&image, ground, renderer).ok_or_else(|| "The image can’t be read.".to_string())
        })
    }

    fn to_save(&self, cx: &App) -> Task<Result<Vec<u8>, String>> {
        if self.ground.is_some() { self.png(cx) } else { Task::ready(Ok(self.image.bytes().to_vec())) }
    }
}

/// Whether a copied image reaches other apps. On Linux GPUI hands them only a copy's text, so they'd find nothing.
pub const COPIES_IMAGES: bool = !cfg!(target_os = "linux");

type Rows = Rc<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

/// Cheap to clone, so the image enlarged has the menu it had where it was.
#[derive(Clone)]
pub struct ImageMenu {
    file: ImageFile,
    more: Option<Rows>,
}

impl ImageMenu {
    pub fn new(file: ImageFile) -> Self {
        Self { file, more: None }
    }

    /// Adds rows after a line, such as those of the file in the worktree it's drawn from.
    #[must_use]
    pub fn with(mut self, rows: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static) -> Self {
        self.more = Some(Rc::new(rows));
        self
    }

    #[must_use]
    pub fn of_diagram(self, mermaid: impl Into<SharedString>) -> Self {
        let mermaid = mermaid.into();
        self.with(move |menu, _, _| {
            let mermaid = mermaid.to_string();
            let copy = menu_row("Copy Mermaid").icon(IconName::CodeXml).copies();
            menu.row(copy.on_choose(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(mermaid.clone()))))
        })
    }

    #[must_use]
    pub fn removed_by(self, remove: Choose) -> Self {
        self.with(move |menu, _, _| {
            let remove = remove.clone();
            menu.row(menu_row("Remove").icon(IconName::Close).removes().on_choose(move |window, cx| remove(window, cx)))
        })
    }

    pub fn rows(&self, menu: Menu, window: &mut Window, cx: &mut App) -> Menu {
        let (copied, saved) = (self.file.clone(), self.file.clone());
        let copy = menu_row("Copy image").icon(IconName::Copy).copies();
        let save = menu_row("Save image as…").icon(IconName::Download);
        let menu = if COPIES_IMAGES {
            menu.row(copy.on_choose(move |window, cx| copy_image(&copied, window, cx)))
        } else {
            menu
        };
        let menu = menu.row(save.on_choose(move |window, cx| save_image(&saved, window, cx)));
        match &self.more {
            Some(more) => more(menu.separator(), window, cx),
            None => menu,
        }
    }

    /// Leaves `framed` as it is under touch. *Not built:* a phone's clipboard takes only text, and it has no folders to
    /// save in.
    pub fn on<E>(self, framed: E, window: &Window) -> AnyElement
    where
        E: RightClickMenu + ParentElement + Styled + IntoElement + 'static,
    {
        match Input::of(window) {
            Input::Pointer => {
                framed.right_click_menu(move |menu, window, cx| self.rows(menu, window, cx), window).into_any_element()
            }
            Input::Touch => framed.into_any_element(),
        }
    }
}

fn copy_image(file: &ImageFile, window: &Window, cx: &App) {
    let png = file.png(cx);
    window
        .spawn(cx, async move |cx| {
            let png = png.await;
            let _ = cx.update(|window, cx| match png {
                Ok(png) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)));
                }
                Err(why) => tell("Couldn’t copy the image", why, window, cx),
            });
        })
        .detach();
}

fn save_image(file: &ImageFile, window: &Window, cx: &App) {
    let bytes = file.to_save(cx);
    let chosen = cx.prompt_for_new_path(&downloads(), Some(&file.name));
    window
        .spawn(cx, async move |cx| {
            let saved = match chosen.await {
                Ok(Ok(Some(path))) => match bytes.await {
                    Ok(bytes) => {
                        cx.background_spawn(async move { std::fs::write(path, bytes).map_err(|e| e.to_string()) }).await
                    }
                    Err(why) => Err(why),
                },
                Ok(Ok(None)) | Err(_) => Ok(()),
                // Such as a Linux desktop with no file chooser.
                Ok(Err(why)) => Err(why.to_string()),
            };
            if let Err(why) = saved {
                let _ = cx.update(|window, cx| tell("Couldn’t save the image", why, window, cx));
            }
        })
        .detach();
}

/// Where the save starts out.
fn downloads() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

fn tell(title: &'static str, why: String, window: &mut Window, cx: &mut App) {
    look::open_dialog(window, cx, move |_, _| {
        let ok = look::button("told-ok", look::ButtonKind::Main, look::ControlSize::Large, "OK");
        look::dialog(title).lead(why.clone()).confirms(ok)
    });
}
