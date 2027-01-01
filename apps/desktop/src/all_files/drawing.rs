use std::ops::Range;

use client_ui::{FileIs, FilePlace};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div};
use look::{LineText, Typeset as _, folder_icon};

use super::browser::{AllFiles, AllFilesEvent, Listing};
use crate::file_comments::current_line;
use crate::file_tree::{Folder, List, Row, chain, comments_mark, file_frame, file_list, folder_row, split};
use crate::workspace_pane::{Listed, Opens};

impl AllFiles {
    pub(super) fn draw_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Listing::Listed(listed) = &self.listing else { return Vec::new() };
        let rows = self.rows.get(range).unwrap_or_default();
        let line_text = LineText::new(window, cx);
        let commented = comments_mark::counts(
            self.review.read(cx).comments.iter().filter(|c| current_line(c.side, c.line, c.range).is_some()),
        );
        // Every name is in the mono font, a file's as a folder's is, since the list is a tree of paths to browse.
        rows.iter()
            .filter_map(|row| match row {
                Row::Folder { path, names, depth, open } => {
                    let (path, names) = (path.clone(), names.clone());
                    let chosen = self.revealed.as_ref().is_some_and(|revealed| chain(&path, &names).contains(revealed));
                    let id = format!("all-folder-{path}");
                    let menu = self.menus.of_row(Listed::folder(FilePlace::AllFiles, &path));
                    let row = folder_row(
                        Folder { id, names: &names, depth: *depth, open: *open, chosen },
                        List::AllFiles,
                        folder_icon(*open, window, cx),
                        window,
                        cx,
                    )
                    .children(comments_mark::mark(
                        &path,
                        if *open { 0 } else { comments_mark::in_folder(&commented, &path) },
                        &line_text,
                        window,
                        cx,
                    ))
                    .on_click(cx.listener(move |t, _, _, cx| t.toggle_folder(&path, &names, cx)))
                    .right_click_menu(menu);
                    Some(row.into_any_element())
                }
                Row::File { index, depth } => {
                    let path = listed.paths.get(*index)?.clone();
                    let count = commented.get(path.as_ref()).copied().unwrap_or_default();
                    Some(self.file_row(path, *depth, count, &line_text, window, cx))
                }
            })
            .collect()
    }

    fn file_row(
        &self,
        path: SharedString,
        depth: usize,
        comments: usize,
        line_text: &LineText,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let showing = match &self.revealed {
            Some(revealed) => *revealed == *path,
            None => self.showing.as_ref() == Some(&path),
        };
        let name = split(&path).1.to_string();
        let menu = self.menus.of_row(Listed {
            place: FilePlace::AllFiles,
            is: FileIs::File,
            path: path.as_ref().into(),
            opens: Opens::File,
        });
        file_frame(format!("all-file-{path}"), &path, depth, showing, window, cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .typeset_code(window, cx)
                    .child(name),
            )
            .children(comments_mark::mark(&path, comments, line_text, window, cx))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(AllFilesEvent::Open(path.clone()))))
            .right_click_menu(menu)
            .into_any_element()
    }
}

impl Render for AllFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let truncated = matches!(&self.listing, Listing::Listed(listed) if listed.truncated);
        let body = match &self.listing {
            Listing::Loading => look::nothing_to_show("Loading…").into_any_element(),
            Listing::Failed(message) => {
                look::nothing_to_show(format!("Couldn't list the files: {message}")).into_any_element()
            }
            Listing::Listed(_) if self.rows.is_empty() => look::nothing_to_show("No files").into_any_element(),
            Listing::Listed(_) => file_list(
                "all-files",
                self.rows.len(),
                &self.scroll,
                cx.processor(|t, range, window, cx| t.draw_rows(range, window, cx)),
            ),
        };
        v_flex()
            .size_full()
            .when(truncated, |d| {
                d.child(look::banner(look::BannerKind::Note).child("There are so many files that some aren't shown"))
            })
            .child(body)
    }
}
