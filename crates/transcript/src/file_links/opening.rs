use std::sync::Arc;

use gpui_kit::{App, SharedString};

use super::address::{Address, FileLink};

type Open = dyn Fn(&FileLink, Option<&str>, &mut App) + Send + Sync;

/// Opens a worktree link in the workspace that owns the text. A reply starts at its root.
#[derive(Clone)]
pub struct FileLinks {
    open: Arc<Open>,
    folder: Option<SharedString>,
}

impl FileLinks {
    pub fn new(open: impl Fn(&FileLink, Option<&str>, &mut App) + Send + Sync + 'static) -> Self {
        Self { open: Arc::new(open), folder: None }
    }

    pub(crate) fn in_folder(&self, folder: &str) -> Self {
        Self { open: self.open.clone(), folder: Some(folder.to_string().into()) }
    }

    pub(crate) fn open_from_call(&self, path: &str, first: Option<u32>) -> impl Fn(&mut App) + use<> {
        let link = FileLink::from_call(path, first);
        let open = self.open.clone();
        move |cx| open(&link, None, cx)
    }

    pub(crate) fn follow(&self, url: &str, cx: &mut App) {
        match Address::read(url) {
            Address::File(link) => (self.open)(&link, self.folder.as_deref(), cx),
            Address::External(url) => cx.open_url(&url),
            Address::Fragment => {}
        }
    }
}
