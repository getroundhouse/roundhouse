//! A web search whose agent completed without sharing its results says `Results not available` and doesn't open, as one
//! with `Nothing found` doesn't.

use client_core::calls::web::{Link, Results};
use client_core::calls::{Fetch, WebSearch};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, SharedString, Styled, Window,
    div,
};
use look::{LineText, Typeset as _};
use protocol::model::site;

use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line};
use crate::find::{self, Marks, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn fetch(fetch: &Fetch, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let mut chip = look::chip(look::ChipKind::Site, look::ChipSize::Regular, site(fetch.url).to_string());
    if protocol::model::web_site(fetch.url).is_some() {
        let url = fetch.url.trim().to_string();
        chip = chip.on_click(toggle.key.element("call-site"), move |cx| cx.open_url(&url));
    }
    let line = call_line(toggle.line_id(), IconName::Globe, Fetch::TITLE).copies(fetch.url.to_string()).chip(chip);
    let opened = || Some(fetched(fetch, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

fn fetched(fetch: &Fetch, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    let answer = answer.and_then(Answer::success).filter(|text| !text.trim().is_empty());
    let asked = fetch.prompt.map(|prompt| {
        let marked = find::marked(prompt.to_string().into(), &toggle.marks(Text::Ask, prompt), &[], None);
        div()
            .px(look::Space::Medium)
            .pt(look::Space::XSmall)
            .pb(look::Space::Small)
            .typeset(look::Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(marked)
    });
    block::frame(cx)
        .child(block::found_label(toggle, Text::Label, fetch.url, window, cx))
        .children(asked)
        .when_some(answer, |d, answer| {
            d.child(block::separator()).child(block::prose(toggle, Text::Answer, answer, window))
        })
}

pub(super) fn shown_fetch(fetch: &Fetch, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    line::shown_failure(answer, false, key, gather);
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Label, fetch.url);
        if let Some(prompt) = fetch.prompt {
            gather.plain(key, Text::Ask, prompt);
        }
        if let Some(answer) = answer.and_then(Answer::success).filter(|text| !text.trim().is_empty()) {
            gather.written(key, Text::Answer, answer);
        }
    });
}

pub(super) fn shown_search(search: &WebSearch, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.plain(key, Text::Pill, search.query);
    line::shown_failure(answer, false, key, gather);
    let Some(results) = results(answer).filter(|results| !results.is_empty()) else { return };
    gather.inside(key, Fold::Output, |gather| {
        for (i, link) in results.links().iter().enumerate() {
            gather.plain(key, Text::nth(Text::Link, i), &link.title);
        }
        if !results.findings().is_empty() {
            gather.written(key, Text::Findings, results.findings());
        }
    });
}

pub(super) fn search(
    search: &WebSearch,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let results = results(answer);
    let can_open = results.as_ref().is_some_and(|results| !results.is_empty());
    let line = call_line(toggle.line_id(), IconName::Globe, WebSearch::TITLE)
        .copies(search.query.to_string())
        .marked_pill(search.query.to_string(), toggle.marks(Text::Pill, search.query))
        .when_some(results.as_ref().and_then(Results::summary), CallLine::note)
        .opens(can_open);
    let opened = || results.and_then(|results| pages(&results, toggle, window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// `None` when there are neither pages nor findings to show.
fn pages(results: &Results, toggle: &Toggle, window: &Window, cx: &App) -> Option<AnyElement> {
    if results.is_empty() {
        return None;
    }
    let links_area = block::scroll_id(&toggle.key.element("links"));
    let line_text = &toggle.shared.line_text;
    let links: Vec<_> = results
        .links()
        .iter()
        .enumerate()
        .map(|(i, link)| {
            let marks = toggle.marks(Text::nth(Text::Link, i), &link.title);
            link_row(Text::nth(Text::Link, i).element(toggle.key), link, &marks, &links_area, line_text, cx)
        })
        .collect();
    let linked = !links.is_empty();
    let findings = Some(results.findings()).filter(|findings| !findings.is_empty());
    let frame = block::frame(cx).when(linked, |d| {
        let id = toggle.key.element("links");
        d.child(block::scrolling(
            &toggle.shared.selection,
            &id,
            div().id(id.clone()).p(look::ROWS_INSET).children(links),
        ))
    });
    Some(
        frame
            .when_some(findings, |d, findings| {
                d.when(linked, |d| d.child(block::separator())).child(block::prose(
                    toggle,
                    Text::Findings,
                    findings,
                    window,
                ))
            })
            .into_any_element(),
    )
}

fn results(answer: Option<&Answer>) -> Option<Results<'_>> {
    let answer = answer?;
    Some(Results::of(answer.success()?, answer.output()))
}

fn link_row(id: ElementId, link: &Link, marks: &Marks, area: &ElementId, line_text: &LineText, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let (url, title): (SharedString, SharedString) = (link.url.clone().into(), link.title.clone().into());
    look::list_row(id, look::RowSize::Small)
        .link(title.clone())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(line_text.body.set(
            div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(find::marked(
                title.clone(),
                marks,
                &[],
                Some(area.clone()),
            )),
        ))
        .child(line_text.detail.set(div().flex_none().text_color(colors.text_faint).child(site(&link.url).to_string())))
        .into_any_element()
}
