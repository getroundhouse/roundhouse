//! A file shows plain from its patch at once, then in colour, then with the file as it was in the diff's commit, to
//! fill in what git left out. One too big to send whole is read a page at a time. The sides are made off the main
//! thread, always from one patch, which is what shows with them.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use client_core::file_text::FileText;
use client_core::{OpenFile, Opening};
use code_view::COLOURED_UP_TO;
use gpui_kit::{AppContext as _, Context, Pixels, SharedString, Task};
use protocol::model::{CommitId, PageLine};

use super::Opened;
use super::feed::{self, CommentAt, Fed, Format};
use super::layout::{self, Note, Old, Row, Shape};
use super::sides::{Extent, Run, Sides, Versions};
use crate::patch::{FilePatch, Hunk};
use crate::review::Review;

type Base = (CommitId, SharedString);

pub struct Shown {
    pub file: FilePatch,
    pub(super) sides: Arc<Sides>,
    /// `None` until enough is known to make it, without waiting for its lines to be highlighted.
    pub versions: Option<Arc<Versions>>,
    /// `None` for a file the change adds, which wasn't there.
    base: Option<Base>,
    old: Option<(OpenFile, Task<()>)>,
    /// The sides were made once the file as it was had been opened, or with nothing to open.
    settled: bool,
    /// Coloured pages of the file as it was, by number, for making the sides again, and those being coloured.
    runs: BTreeMap<u32, Arc<Run>>,
    colouring: BTreeSet<u32>,
}

/// The sides being made, so only the newest are shown, and a diff loaded again with what they're being made from
/// doesn't make them again.
#[derive(Default)]
struct Making {
    count: u64,
    from: Option<(FilePatch, Option<Base>)>,
    settled: bool,
}

/// The view that owns the comparison and redraws when its lines arrive.
pub trait Host: Sized + 'static {
    fn comparison(&mut self) -> &mut Comparison;
}

#[derive(Default)]
pub struct Comparison {
    pub shown: Option<Shown>,
    making: Making,
    stale: bool,
}

impl Comparison {
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    pub fn needs_layout(&mut self) -> bool {
        std::mem::take(&mut self.stale)
    }

    fn lay_out_again<T: Host>(&mut self, cx: &mut Context<T>) {
        self.invalidate();
        cx.notify();
    }

    pub fn show_file<T: Host>(&mut self, review: &gpui_kit::Entity<Review>, showing: bool, cx: &mut Context<T>) {
        let review = review.read(cx);
        let found = review.file().filter(|file| showing && !file.is_binary()).cloned();
        let Some(file) = found else {
            self.making = Making { count: self.making.count + 1, from: None, settled: false };
            self.shown = None;
            self.lay_out_again(cx);
            return;
        };
        let (base, (hub, id)) = (review.base_commit().cloned().zip(file.old_path().cloned()), review.source());
        let from = Some((file.clone(), base.clone()));
        if self.making.from == from {
            return;
        }
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.file.path() == file.path() && shown.base == base)
        {
            // One that couldn't be opened is opened again, and taken in once it is.
            if let Some((old, _)) = &shown.old
                && old.open_again()
            {
                shown.settled = false;
            }
            if shown.refresh_versions(&file) {
                cx.notify();
            }
            if self.making.from.is_none() && shown.file == file {
                return;
            }
        } else {
            let old = base.as_ref().map(|(commit, path)| hub.open_file(&id, commit, path));
            self.shown = Some(Shown::plain(file.clone(), base.clone(), old, cx));
            self.lay_out_again(cx);
        }
        self.making = Making { count: self.making.count + 1, from, settled: false };
        self.make_sides(file, cx);
    }

    fn make_sides<T: Host>(&mut self, file: FilePatch, cx: &mut Context<T>) {
        let Some(shown) = self.shown.as_ref() else { return };
        let old = shown.old.as_ref().map(|(old, _)| old.read(Opening::clone));
        let settled = !matches!(old, Some(Opening::Opening));
        self.making.settled = settled;
        let (make, language) = (self.making.count, look::language(file.path()).to_string());
        cx.spawn(async move |this, cx| {
            let making = cx.background_spawn(async move {
                let lines: usize = file.hunks().iter().flat_map(Hunk::lines).map(|line| line.text.len()).sum();
                let hunks = (lines <= COLOURED_UP_TO).then_some(language.as_str());
                let sides = match &old {
                    Some(Opening::Text(text)) if is_whole(text) => {
                        Sides::with_base(&file, &whole(text), Some(&language))
                    }
                    Some(Opening::Text(text)) => Sides::in_part(&file, text.lines(), hunks),
                    _ => Sides::from_patch(&file, hunks),
                };
                (file, sides)
            });
            let (file, sides) = making.await;
            let _ = this.update(cx, |t, cx| {
                let t = t.comparison();
                if make == t.making.count {
                    t.making.from = None;
                    t.making.settled = false;
                    t.made(file, sides, settled, cx);
                }
            });
        })
        .detach();
    }

    fn made<T: Host>(&mut self, file: FilePatch, mut sides: Sides, settled: bool, cx: &mut Context<T>) {
        let Some(shown) = self.shown.as_mut() else { return };
        if matches!(sides.extent, Extent::InPart(_)) {
            for run in shown.runs.values() {
                sides.add(&file, run);
            }
        }
        (shown.file, shown.sides, shown.settled) = (file, Arc::new(sides), settled);
        self.lay_out_again(cx);
        self.old_changed(cx);
    }

    fn old_changed<T: Host>(&mut self, cx: &mut Context<T>) {
        let Some(shown) = self.shown.as_mut() else { return };
        let Some(opening) = shown.old.as_ref().map(|(old, _)| old.read(Opening::clone)) else { return };
        let text = match opening {
            Opening::Opening => return,
            Opening::Text(text) if is_whole(&text) => {
                let latest = self.making.from.as_ref().map_or(&shown.file, |(file, _)| file).clone();
                if shown.set_versions(Versions::with_base(&latest, &whole(&text))) {
                    cx.notify();
                }
                // Supersede an in-flight build started before the base opened, rather than waiting for it.
                if !shown.settled && (self.making.from.is_none() || !self.making.settled) {
                    self.making = Making {
                        count: self.making.count + 1,
                        from: Some((latest.clone(), shown.base.clone())),
                        settled: false,
                    };
                    self.make_sides(latest, cx);
                }
                return;
            }
            Opening::Text(text) => text,
            Opening::NotText | Opening::Failed => {
                shown.settled = true;
                cx.notify();
                return;
            }
        };
        let learns = !shown.settled && self.making.from.is_none();
        if learns {
            // The patch is coloured already, so the sides only learn how long the file is.
            Arc::make_mut(&mut shown.sides).extent = Extent::InPart(text.lines());
            shown.settled = true;
        }
        // Pages read while the sides are being made are coloured too, for the sides to be made with.
        let colours = !shown.settled || matches!(shown.sides.extent, Extent::InPart(_));
        if learns {
            self.lay_out_again(cx);
        } else {
            cx.notify();
        }
        if colours {
            self.colour_pages(&text, cx);
        }
    }

    fn colour_pages<T: Host>(&mut self, text: &FileText, cx: &mut Context<T>) {
        let Some(shown) = self.shown.as_mut() else { return };
        let new: Vec<(u32, Range<u32>, Vec<PageLine>)> = text
            .pages()
            .filter(|(index, ..)| !shown.runs.contains_key(index) && !shown.colouring.contains(index))
            .map(|(index, lines, page)| (index, lines, page.to_vec()))
            .collect();
        if new.is_empty() {
            return;
        }
        shown.colouring.extend(new.iter().map(|(index, ..)| *index));
        let (base, language) = (shown.base.clone(), look::language(shown.file.path()).to_string());
        cx.spawn(async move |this, cx| {
            let colouring = cx.background_spawn(async move {
                let coloured = |(index, lines, page): (u32, Range<u32>, Vec<PageLine>)| {
                    let bytes: usize = page.iter().map(|line: &PageLine| line.text.len()).sum();
                    (index, Run::from_page(&lines, &page, (bytes <= COLOURED_UP_TO).then_some(&*language)))
                };
                new.into_iter().map(coloured).collect::<Vec<_>>()
            });
            let runs = colouring.await;
            let _ = this.update(cx, |t, cx| t.comparison().coloured(base.as_ref(), runs, cx));
        })
        .detach();
    }

    fn coloured<T: Host>(&mut self, base: Option<&Base>, runs: Vec<(u32, Run)>, cx: &mut Context<T>) {
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.base.as_ref() == base) else { return };
        let in_part = matches!(shown.sides.extent, Extent::InPart(_));
        for (index, run) in runs {
            shown.colouring.remove(&index);
            if in_part {
                Arc::make_mut(&mut shown.sides).add(&shown.file, &run);
            }
            shown.runs.insert(index, Arc::new(run));
        }
        self.lay_out_again(cx);
    }

    /// The sides are in colour, with the file as it was if that could be opened.
    pub fn is_ready(&self) -> bool {
        let settled = self.shown.as_ref().is_some_and(|shown| shown.settled);
        self.making.from.is_none() && settled
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn has_read_the_base(&self) -> bool {
        let old = self.shown.as_ref().and_then(|shown| shown.old.as_ref());
        old.is_some_and(|(old, _)| old.read(|opening| matches!(opening, Opening::Text(_))))
    }
}

impl Shown {
    /// Lay out one file in the chosen format. The host can use the rows right away and build
    /// their code and line numbers off the main thread.
    pub fn layout(
        &self,
        opened: &Opened,
        format: Format,
        everything: bool,
        notes: &[Note],
        marked: CommentAt,
        gutter: Pixels,
    ) -> (Arc<[Row]>, impl Future<Output = Fed> + Send + use<>) {
        let sides = self.sides.clone();
        let known = sides.known().unwrap_or_default();
        let old = match sides.extent {
            Extent::Hunks => Old::Hunks,
            Extent::Whole(lines) => Old::Whole(lines),
            Extent::InPart(lines) => Old::InPart { lines, known: &known },
        };
        let commit = self.base.as_ref().map(|(commit, _)| commit);
        let split = format == Format::Split;
        let laid = layout::rows(&Shape { file: &self.file, old, opened, commit, split, everything, notes });
        if let Some((old, _)) = &self.old
            && !laid.missing.is_empty()
        {
            old.want(&laid.missing);
        }
        let rows: Arc<[Row]> = laid.rows.into();
        let highest = feed::highest(&self.file, sides.extent.lines());
        (rows.clone(), async move { feed::feed(&rows, &sides, format, marked, (highest, gutter)) })
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn new_line(&self, number: u32) -> Option<SharedString> {
        Some(self.sides.new.line(number)?.text.clone())
    }

    fn plain<T: Host>(file: FilePatch, base: Option<Base>, old: Option<OpenFile>, cx: &mut Context<T>) -> Self {
        let old = old.map(|old| {
            let changed = old.changed().clone();
            let hearing = cx.spawn(async move |this, cx| {
                while changed.recv_async().await.is_ok() {
                    if this.update(cx, |t, cx| t.comparison().old_changed(cx)).is_err() {
                        return;
                    }
                }
            });
            (old, hearing)
        });
        let settled = old.is_none();
        let versions = Versions::from_patch(&file).map(Arc::new);
        let sides = Arc::new(Sides::plain(&file));
        Self { file, sides, versions, base, old, settled, runs: BTreeMap::new(), colouring: BTreeSet::new() }
    }

    /// Keeps the same `Arc` when unchanged, so the rendered document isn't rebuilt for nothing.
    fn refresh_versions(&mut self, file: &FilePatch) -> bool {
        let versions = match &self.old {
            None => Versions::from_patch(file),
            Some((old, _)) => old.read(|opening| match opening {
                Opening::Text(text) if is_whole(text) => Versions::with_base(file, &whole(text)),
                Opening::Opening | Opening::Text(_) | Opening::NotText | Opening::Failed => None,
            }),
        };
        self.set_versions(versions)
    }

    fn set_versions(&mut self, versions: Option<Versions>) -> bool {
        if self.versions.as_deref() == versions.as_ref() {
            return false;
        }
        self.versions = versions.map(Arc::new);
        true
    }

    pub fn old_opened(&self) -> bool {
        self.old.as_ref().is_none_or(|(old, _)| old.read(|opening| !matches!(opening, Opening::Opening)))
    }
}

fn is_whole(text: &FileText) -> bool {
    text.is_whole() && !text.has_cut_lines()
}

fn whole(text: &FileText) -> String {
    text.pages().flat_map(|(_, _, lines)| lines).fold(String::new(), |mut whole, line| {
        whole.push_str(&line.text);
        whole.push('\n');
        whole
    })
}
