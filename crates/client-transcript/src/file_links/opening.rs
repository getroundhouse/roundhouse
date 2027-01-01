use std::sync::Arc;

use client_ui::{FilePlace, web_link_rows};
use gpui_kit::{App, SharedString, Window};
use look::Menu;
use protocol::attachment::Attachment;

use super::address::{Address, FileLink};

type Open = dyn Fn(&FileLink, Option<&str>, &mut App) + Send + Sync;
type Rows = dyn Fn(&FileLink, Option<&str>, FilePlace, Menu, &mut Window, &mut App) -> Menu + Send + Sync;
type OpenAttachment = dyn Fn(&Attachment, &mut App) + Send + Sync;

/// Opens a worktree link in the workspace that owns the text. A reply starts at its root.
#[derive(Clone)]
pub struct FileLinks {
    open: Arc<Open>,
    rows: Option<Arc<Rows>>,
    folder: Option<SharedString>,
    pub(crate) attachment: Option<Arc<OpenAttachment>>,
}

impl FileLinks {
    pub fn new(open: impl Fn(&FileLink, Option<&str>, &mut App) + Send + Sync + 'static) -> Self {
        Self { open: Arc::new(open), rows: None, folder: None, attachment: None }
    }

    /// What a right-click on a link offers. `rows` leaves the menu as it is for a link that leads to nothing here.
    #[must_use]
    pub fn with_menu(
        mut self,
        rows: impl Fn(&FileLink, Option<&str>, FilePlace, Menu, &mut Window, &mut App) -> Menu + Send + Sync + 'static,
    ) -> Self {
        self.rows = Some(Arc::new(rows));
        self
    }

    #[must_use]
    pub fn with_attachments(mut self, open: impl Fn(&Attachment, &mut App) + Send + Sync + 'static) -> Self {
        self.attachment = Some(Arc::new(open));
        self
    }

    pub(crate) fn in_folder(&self, folder: &str) -> Self {
        Self { folder: Some(folder.to_string().into()), ..self.clone() }
    }

    pub(crate) fn open_from_call(&self, link: FileLink) -> impl Fn(&mut App) + use<> {
        let open = self.open.clone();
        move |cx| open(&link, None, cx)
    }

    /// `None` for an address that isn't a file's.
    pub(crate) fn menu(
        &self,
        url: &str,
        place: FilePlace,
    ) -> Option<impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static> {
        let Address::File(link) = Address::read(url) else { return None };
        self.menu_of(link, place)
    }

    pub(crate) fn menu_of(
        &self,
        link: FileLink,
        place: FilePlace,
    ) -> Option<impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static> {
        let (rows, folder) = (self.rows.clone()?, self.folder.clone());
        Some(move |menu, window: &mut Window, cx: &mut App| rows(&link, folder.as_deref(), place, menu, window, cx))
    }

    /// For a link that's words, rather than a chip.
    pub(crate) fn rows_of(&self, url: &str, menu: Menu, window: &mut Window, cx: &mut App) -> Menu {
        match Address::read(url) {
            Address::File(link) => match self.menu_of(link, FilePlace::Chip) {
                Some(rows) => rows(menu, window, cx),
                None => menu,
            },
            Address::External(url) => web_link_rows(menu, &url),
            Address::Fragment => menu,
        }
    }

    pub(crate) fn follow(&self, url: &str, cx: &mut App) {
        match Address::read(url) {
            Address::File(link) => (self.open)(&link, self.folder.as_deref(), cx),
            Address::External(url) => cx.open_url(&url),
            Address::Fragment => {}
        }
    }
}
