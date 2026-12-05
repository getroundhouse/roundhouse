use anyhow::{Context as _, Result};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use spec_index::{Area, Block, Confirmation, Index, LinkedTest, NOT_BUILT, Screen, Section, UNCONFIRMED};
use std::path::{Path, PathBuf};

const STYLE: &str = include_str!("../page.css");

const TO_THE_SPEC: &str = "../../docs/spec/";

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("making {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to).with_context(|| format!("copying to {}", to.display()))?;
        }
    }
    Ok(())
}

pub(crate) fn write(index: &Index, spec: &Path, out: &Path) -> Result<PathBuf> {
    let screens = out.join("screens");
    // So a screen the spec has dropped goes too.
    match std::fs::remove_dir_all(&screens) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
    .with_context(|| format!("clearing {}", screens.display()))?;
    copy_all(&spec.join("screens"), &screens)?;
    let write = |name: &str, contents: String| {
        let path = out.join(name);
        std::fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))?;
        anyhow::Ok(path)
    };
    write("index.json", serde_json::to_string_pretty(index)?)?;
    let page = write("index.html", draw(index).into_string())?;
    Ok(page.canonicalize()?)
}

pub(crate) fn draw(index: &Index) -> Markup {
    let (all, confirmed) = index
        .files()
        .map(counts)
        .fold((0, 0), |(all, confirmed), (screens, of_them)| (all + screens, confirmed + of_them));
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "The spec" }
                style { (PreEscaped(STYLE)) }
            }
            body {
                // The areas are in the header, so they stay at the top as the page scrolls.
                header {
                    div.title {
                        h1 { "The spec" }
                        p { (confirmed) " of " (all) " screens confirmed" }
                        label { input type="checkbox" id="only-unconfirmed"; " Only what isn't confirmed" }
                        a.design href="design.html" { "The design system" }
                    }
                    nav {
                        ul {
                            // A feature's file comes after its area's, as it does down the page.
                            @for file in index.files() {
                                @let (screens, confirmed) = counts(file);
                                li { a href={ "#" (file.file) } { (file.title) } " " span { (confirmed) " of " (screens) } }
                            }
                        }
                    }
                }
                main {
                    @for file in index.files() { (draw_area(file)) }
                }
            }
        }
    }
}

fn draw_area(area: &Area) -> Markup {
    let (screens, confirmed) = counts(area);
    let unconfirmed_rules: usize = area.blocks().map(|block| block.unconfirmed).sum();
    let unconfirmed_tests = area.blocks().flat_map(|block| &block.tests).filter(|test| test.unconfirmed).count();
    let unpictured = area.blocks().filter(|block| block.lead.is_some() && block.screens.is_empty()).count();
    let untested = area.blocks().filter(|block| block.lacks_a_test()).count();
    html! {
        section.area id=(area.file) {
            h2 { (area.title) }
            p.about { (area.covers.trim_end_matches('.')) ". " a href={ (TO_THE_SPEC) (area.file) } { (area.file) } }
            p.counts {
                (confirmed) " of " (screens) " screens confirmed, " (unconfirmed_rules) " rules unconfirmed, "
                (unconfirmed_tests) " tests unconfirmed, " (unpictured) " rules with no picture, "
                (untested) " rules with no test"
            }
            @for section in &area.sections { (draw_section(section)) }
        }
    }
}

fn draw_section(section: &Section) -> Markup {
    html! {
        div.part {
            @if let Some(title) = &section.title {
                @if section.depth > 2 { h4 { (title) } } @else { h3 { (title) } }
            }
            @for block in &section.blocks { (draw_block(block)) }
        }
    }
}

fn draw_block(block: &Block) -> Markup {
    let unconfirmed = block.unconfirmed > 0 || block.tests.iter().any(|test| test.unconfirmed);
    let to_confirm = unconfirmed || block.screens.iter().any(|screen| screen.confirmation != Confirmation::Confirmed);
    let on_their_own = block.html.is_empty();
    let caption = block.screens.first().and_then(|screen| screen.caption.as_deref()).filter(|_| on_their_own);
    html! {
        div.row.to-confirm[to_confirm] {
            div.words {
                @if let Some(lead) = &block.lead {
                    details {
                        summary {
                            span.lead { (PreEscaped(lead)) }
                            @if unconfirmed { " " em.mark.unconfirmed { "Unconfirmed" } }
                            @if block.not_built { " " em.mark.not-built { "Not built" } }
                            @if block.screens.is_empty() { " " span.no-picture { "No picture" } }
                            @if block.lacks_a_test() { " " span.no-test { "No test" } }
                        }
                        div.rest {
                            (marked(&block.html))
                            @if !block.tests.is_empty() { (draw_tests(&block.tests)) }
                        }
                    }
                } @else if let Some(caption) = caption {
                    (marked(caption))
                } @else {
                    (marked(&block.html))
                }
            }
            div.pictures {
                @for screen in &block.screens { (draw_screen(screen, !on_their_own)) }
            }
        }
    }
}

/// The tests that hold a rule's detail, by their names, which say what each holds.
fn draw_tests(tests: &[LinkedTest]) -> Markup {
    html! {
        ul.tests {
            @for test in tests {
                li {
                    (test.name.replace('_', " "))
                    @if test.unconfirmed { " " em.mark.unconfirmed { "Unconfirmed" } }
                    " " code.where { (test.path) ":" (test.line) }
                }
            }
        }
    }
}

fn draw_screen(screen: &Screen, captioned: bool) -> Markup {
    let (class, status) = match screen.confirmation {
        Confirmation::Confirmed => ("confirmed", "Confirmed"),
        Confirmation::Unconfirmed => ("unconfirmed", "Unconfirmed"),
        Confirmation::NoCaption => ("no-caption", "No caption"),
    };
    // At the size it has in the app, since the gallery draws at twice that, and known before it loads, so the page
    // doesn't move under a link to an area while the images above it load.
    let half = screen.size.map(|size| (size.width / 2, size.height / 2));
    html! {
        figure.screen.(class) id={ "screen-" (screen.name.as_str()) } {
            a href=(screen.image) {
                img src=(screen.image)
                    width=[half.map(|(width, _)| width)]
                    height=[half.map(|(_, height)| height)]
                    alt=(screen.alt)
                    loading="lazy";
            }
            figcaption {
                span.status { (status) } " " code { (screen.name.as_str()) }
                @if let Some(caption) = screen.caption.as_ref().filter(|_| captioned) { " " (marked(caption)) }
            }
        }
    }
}

/// All the area's screens, and those confirmed.
fn counts(area: &Area) -> (usize, usize) {
    area.screens().fold((0, 0), |(all, confirmed), screen| {
        (all + 1, confirmed + usize::from(screen.confirmation == Confirmation::Confirmed))
    })
}

/// `html` with its *Unconfirmed* and *Not built* marks styled. It isn't escaped again, since it's made from the
/// spec.
pub(crate) fn marked(html: &str) -> PreEscaped<String> {
    let marked = html
        .replace(UNCONFIRMED, "<em class=\"mark unconfirmed\">Unconfirmed")
        .replace(NOT_BUILT, "<em class=\"mark not-built\">Not built");
    PreEscaped(marked)
}
