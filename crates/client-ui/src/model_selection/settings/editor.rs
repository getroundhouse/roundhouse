use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, Pixels, Subscription, Window, px};
use protocol::client::agent_catalog::Catalog;
use protocol::model::Rev;
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevelId};

use super::super::{Choices, Picker};

pub struct SavePreferences(pub ModelPreferences);

impl EventEmitter<SavePreferences> for Editor {}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Preview {
    pub workspace: Option<(String, Choices)>,
    pub chat: Option<Choices>,
}

pub struct Editor {
    pub(super) prefs: ModelPreferences,
    pub(super) all: Choices,
    pub(super) preview: Preview,
    pub(super) selected: ScaleLevelId,
    pub(super) width: Pixels,
    pub(super) page: Page,
    pub(super) start_open: bool,
    pub(super) error: Option<String>,
    save: Save,
    pub(super) select_after_save: Option<ScaleLevelId>,
    pub(super) speed_filter: Entity<InputState>,
    pub(super) faster: bool,
    _filter: Subscription,
}

enum Save {
    Idle,
    Sending(Rev),
    Committed(Rev),
}

pub(super) enum Page {
    Levels,
    Detail,
    Assign(Entity<Picker>, Option<Length>),
    Length(Length),
    Speeds,
}

#[derive(Clone)]
pub(super) struct Length {
    pub index: usize,
    pub removing: bool,
    pub choice: Option<ModelChoice>,
    pub start: Option<ScaleLevelId>,
}

impl Editor {
    pub fn open(
        catalog: Arc<Catalog>,
        preview: Preview,
        level: Option<ScaleLevelId>,
        width: Pixels,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> Option<Entity<Self>> {
        let prefs = catalog.preferences.clone().filter(ModelPreferences::valid)?;
        let selected = level.filter(|id| prefs.level(*id).is_some()).unwrap_or(prefs.start_level_id);
        Some(cx.new(|cx| {
            let speed_filter = cx.new(|cx| InputState::new(window, cx).placeholder("Search models and agents"));
            let filter = cx.subscribe(&speed_filter, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            Self {
                prefs,
                selected,
                preview,
                width,
                all: Choices::for_settings(catalog),
                page: if level.is_some() { Page::Detail } else { Page::Levels },
                save: Save::Idle,
                select_after_save: None,
                start_open: false,
                error: None,
                speed_filter,
                faster: false,
                _filter: filter,
            }
        }))
    }

    pub fn update(&mut self, catalog: Arc<Catalog>, preview: Preview, width: Pixels, cx: &mut Context<Self>) {
        let Some(prefs) = catalog.preferences.as_ref().filter(|p| p.valid()) else { return };
        let refresh = self.all.catalog.as_ref() != Some(&catalog);
        if !refresh && self.width == width && self.preview == preview {
            return;
        }
        self.width = width;
        self.preview = preview;
        if refresh {
            self.adopt(prefs);
            self.all = Choices::for_settings(catalog);
        }
        if let Page::Assign(picker, _) = &self.page {
            let mut choices = self.all.clone();
            choices.current.clone_from(&picker.read(cx).choices.current);
            picker.update(cx, |t, cx| t.update(choices, self.assignment_width(), None, cx));
        }
        cx.notify();
    }

    fn adopt(&mut self, prefs: &ModelPreferences) {
        if self.prefs == *prefs {
            return;
        }
        if matches!(self.page, Page::Length(_) | Page::Assign(..)) {
            self.error = Some("Model settings changed. Try your edit again.".into());
            self.page = Page::Detail;
        }
        self.start_open = false;
        if prefs.level(self.selected).is_none() {
            self.selected = prefs.start_level_id;
        }
        self.prefs.clone_from(prefs);
        if let Save::Committed(rev) = self.save {
            self.finish_save(rev);
        }
    }

    pub(super) fn saving(&self) -> bool {
        !matches!(self.save, Save::Idle)
    }

    pub fn saved(&mut self, result: Result<Rev, String>, cx: &mut Context<Self>) {
        match (&self.save, result) {
            // The hub checks the revision we edited. Wait only while the catalog still shows it.
            (Save::Sending(base), Ok(rev)) if self.prefs.rev == *base && rev != *base => {
                self.save = Save::Committed(rev);
            }
            (_, Ok(rev)) => self.finish_save(rev),
            (_, Err(message)) => {
                self.save = Save::Idle;
                self.select_after_save = None;
                self.error = Some(message);
            }
        }
        cx.notify();
    }

    fn finish_save(&mut self, rev: Rev) {
        self.save = Save::Idle;
        if let Some(id) = self.select_after_save.take()
            && self.prefs.rev == rev
            && self.prefs.level(id).is_some()
        {
            self.selected = id;
        }
    }

    pub(super) fn narrow(&self) -> bool {
        self.width < px(740.0)
    }

    pub(super) fn at(&self) -> usize {
        self.prefs.levels.iter().position(|l| l.id == self.selected).unwrap_or(0)
    }

    pub(super) fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.select_after_save = None;
        self.start_open = false;
        self.error = None;
        cx.notify();
    }

    /// Whether something is open over the levels. A wide page shows the open level beside them.
    pub fn can_go_back(&self) -> bool {
        match self.page {
            Page::Levels => false,
            Page::Detail => self.narrow(),
            Page::Assign(..) | Page::Length(_) | Page::Speeds => true,
        }
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Assign(..) | Page::Length(_) => self.show(Page::Detail, cx),
            Page::Levels | Page::Detail | Page::Speeds => self.show(Page::Levels, cx),
        }
    }

    pub(super) fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ModelPreferences)) {
        let mut prefs = self.prefs.clone();
        change(&mut prefs);
        if self.prefs.levels != prefs.levels {
            prefs.custom = true;
        }
        self.save(prefs, cx);
    }

    pub(super) fn save(&mut self, prefs: ModelPreferences, cx: &mut Context<Self>) {
        if self.prefs.rev != prefs.rev {
            self.error = Some("Model settings changed. Try your edit again.".into());
            cx.notify();
            return;
        }
        if self.saving() || !prefs.valid() || self.prefs == prefs {
            return;
        }
        self.save = Save::Sending(prefs.rev);
        self.error = None;
        cx.emit(SavePreferences(prefs));
        cx.notify();
    }
}
