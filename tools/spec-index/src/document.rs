use std::path::Path;

use anyhow::{Context as _, Result, anyhow};
use markdown::mdast::{self, Image, ListItem, Node};
use markdown::{Options, ParseOptions};

use crate::{Area, Block, Confirmation, NOT_BUILT, Places, Screen, ScreenName, Section, Table, UNCONFIRMED, slug};

pub fn area(file: &str, covers: &str, text: &str) -> Result<Area> {
    // The parser panics on some texts, as the comment on it in the workspace's manifest says.
    let tree = std::panic::catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm()))
        .map_err(|_| anyhow!("{file}: the parser panicked"))?
        .map_err(|message| anyhow!("{file}: {message}"))?;
    let nodes = tree.children().map_or(&[][..], Vec::as_slice);
    let reader = Reader { file, text };
    let mut title = None;
    let mut sections = vec![Section { title: None, depth: 2, blocks: Vec::new() }];
    for (ix, node) in nodes.iter().enumerate() {
        #[expect(clippy::wildcard_enum_match_arm, reason = "only a heading starts a section")]
        let blocks = match node {
            Node::Heading(heading) if heading.depth == 1 => {
                title = Some(node.to_string());
                continue;
            }
            Node::Heading(heading) => {
                sections.push(Section { title: Some(node.to_string()), depth: heading.depth, blocks: Vec::new() });
                continue;
            }
            _ => &mut sections.last_mut().context("there's always a section")?.blocks,
        };
        #[expect(clippy::wildcard_enum_match_arm, reason = "only a list holds several rules")]
        match node {
            // Each rule on its own. A numbered list is steps in order, which read together.
            Node::List(list) if !list.ordered => {
                for item in &list.children {
                    let Node::ListItem(item) = item else { continue };
                    blocks.push(reader.item(item)?);
                }
            }
            _ => reader.top(nodes, ix, blocks)?,
        }
    }
    let title = title.with_context(|| format!("{file} has no title"))?;
    Ok(Area {
        file: file.to_string(),
        title,
        covers: covers.to_string(),
        parts: Vec::new(),
        // A heading is kept with nothing under it but deeper headings, so theirs are read under it.
        sections: sections
            .into_iter()
            .filter(|section| section.title.is_some() || !section.blocks.is_empty())
            .collect(),
    })
}

struct Reader<'a> {
    pub(super) file: &'a str,
    pub(super) text: &'a str,
}

impl Reader<'_> {
    /// A run of images is one block, as it has one caption.
    pub(super) fn top(&self, nodes: &[Node], ix: usize, blocks: &mut Vec<Block>) -> Result<()> {
        let node = &nodes[ix];
        let in_a_run = ix > 0 && images(&nodes[ix - 1]).is_some();
        if let Some(images) = images(node) {
            let caption = self.caption(nodes, ix)?;
            let screens = images.into_iter().map(|image| self.screen(image, caption.clone()));
            match blocks.last_mut() {
                Some(run) if in_a_run => run.screens.extend(screens),
                _ => blocks.push(Block { screens: screens.collect(), ..self.block(None, "")? }),
            }
        } else if !captions_the_next(nodes, ix) {
            blocks.push(self.block(Some(node), self.source(node)?)?);
        }
        Ok(())
    }

    fn screen(&self, image: &Image, caption: Option<String>) -> Screen {
        let name = Path::new(&image.url).file_stem().map_or_else(|| image.url.clone(), |s| s.to_string_lossy().into());
        // A caption says so only in a file not yet rewritten. In any other, the screen's gallery does, which
        // `Index::link_pictures` reads.
        let confirmation = match &caption {
            None => Confirmation::NoCaption,
            Some(caption) if caption.contains(UNCONFIRMED) => Confirmation::Unconfirmed,
            Some(_) => Confirmation::Confirmed,
        };
        Screen {
            name: ScreenName(name),
            image: from_the_spec(self.file, &image.url),
            alt: image.alt.clone(),
            size: None,
            caption,
            confirmation,
            places: Places::new(),
        }
    }

    pub(super) fn item(&self, item: &ListItem) -> Result<Block> {
        let children = &item.children;
        let mut words = Vec::new();
        let mut screens = Vec::new();
        for (ix, child) in children.iter().enumerate() {
            if let Some(images) = images(child) {
                let caption = self.caption(children, ix)?;
                screens.extend(images.into_iter().map(|image| self.screen(image, caption.clone())));
            } else if ix == 0 || !captions_the_next(children, ix) {
                // The rule's own words, even when they caption the screens right under them.
                words.push(self.unindented(child)?);
            }
        }
        Ok(Block { screens, ..self.block(children.first(), &words.join("\n\n"))? })
    }

    pub(super) fn block(&self, first: Option<&Node>, markdown: &str) -> Result<Block> {
        let html = if markdown.is_empty() { String::new() } else { self.html(markdown)? };
        let strong = match first {
            Some(Node::Paragraph(paragraph)) => {
                paragraph.children.first().filter(|first| matches!(first, Node::Strong(_)))
            }
            _ => None,
        };
        let lead = strong.map(|strong| self.words(self.source(strong)?)).transpose()?;
        let table = match first {
            Some(Node::Table(table)) => Some(self.table(table)?),
            _ => None,
        };
        Ok(Block {
            lead,
            slug: strong.map(|strong| slug(&strong.to_string())),
            tests: Vec::new(),
            pictures: Vec::new(),
            unconfirmed: html.matches(UNCONFIRMED).count(),
            not_built: html.contains(NOT_BUILT),
            html,
            words: markdown.split_whitespace().count(),
            screens: Vec::new(),
            table,
        })
    }

    fn table(&self, table: &mdast::Table) -> Result<Table> {
        let mut rows = table.children.iter().map(|row| {
            let cells = row.children().map_or(&[][..], Vec::as_slice);
            cells.iter().map(|cell| self.cell(cell)).collect::<Result<Vec<_>>>()
        });
        let header = rows.next().transpose()?.unwrap_or_default();
        Ok(Table { header, rows: rows.collect::<Result<_>>()? })
    }

    fn cell(&self, cell: &Node) -> Result<String> {
        let words = cell.children().map_or(&[][..], Vec::as_slice);
        let (Some(first), Some(last)) = (words.first(), words.last()) else { return Ok(String::new()) };
        let at = |node: &Node| node.position().context("the parser gives every node a position").cloned();
        let source = self.text.get(at(first)?.start.offset..at(last)?.end.offset).context("a cell is in its file")?;
        self.words(source)
    }

    /// `markdown` as HTML, without the paragraph the renderer puts it in, since it goes among other words.
    fn words(&self, markdown: &str) -> Result<String> {
        let html = self.html(markdown)?;
        Ok(html.trim_end().trim_start_matches("<p>").trim_end_matches("</p>").to_string())
    }

    /// The caption, as HTML, of the images at `ix`: the paragraph right above them, or above the run of images
    /// they're in, if it starts in bold.
    pub(super) fn caption(&self, nodes: &[Node], ix: usize) -> Result<Option<String>> {
        let above = nodes[..ix].iter().rev().find(|node| images(node).is_none());
        above.filter(|above| starts_in_bold(above)).map(|above| self.html(self.source(above)?)).transpose()
    }

    pub(super) fn source(&self, node: &Node) -> Result<&str> {
        let position = node.position().context("the parser gives every block a position")?;
        self.text.get(position.start.offset..position.end.offset).context("a block's position is in its file")
    }

    /// A block in a list item as it would read at the left margin: its lines after the first are indented as far as
    /// the item's words, so that much goes from each.
    pub(super) fn unindented(&self, node: &Node) -> Result<String> {
        let indent = node.position().context("the parser gives every block a position")?.start.column - 1;
        let mut lines = self.source(node)?.lines();
        let first = lines.next().unwrap_or_default();
        let rest = lines.map(|line| {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            &line[spaces.min(indent)..]
        });
        Ok(std::iter::once(first).chain(rest).collect::<Vec<_>>().join("\n"))
    }

    pub(super) fn html(&self, markdown: &str) -> Result<String> {
        std::panic::catch_unwind(|| markdown::to_html_with_options(markdown, &Options::gfm()))
            .map_err(|_| anyhow!("{}: the parser panicked", self.file))?
            .map_err(|message| anyhow!("{}: {message}", self.file))
    }
}

/// `url`, which the file at `file` gives from its own folder, as a path from `docs/spec/`. So `../screens/chat.png` in
/// `chats/tool-calls.md` is `screens/chat.png`, as it is in `chats.md`.
pub(super) fn from_the_spec(file: &str, url: &str) -> String {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for part in url.split('/') {
        match part {
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The images, if the block is a paragraph of nothing else.
fn images(block: &Node) -> Option<Vec<&Image>> {
    let Node::Paragraph(paragraph) = block else { return None };
    let mut images = Vec::new();
    for child in &paragraph.children {
        #[expect(clippy::wildcard_enum_match_arm, reason = "anything but an image or a space is words")]
        match child {
            Node::Image(image) => images.push(image),
            Node::Text(text) if text.value.trim().is_empty() => {}
            _ => return None,
        }
    }
    (!images.is_empty()).then_some(images)
}

fn captions_the_next(blocks: &[Node], ix: usize) -> bool {
    starts_in_bold(&blocks[ix]) && blocks.get(ix + 1).is_some_and(|next| images(next).is_some())
}

fn starts_in_bold(block: &Node) -> bool {
    matches!(block, Node::Paragraph(paragraph) if matches!(paragraph.children.first(), Some(Node::Strong(_))))
}
