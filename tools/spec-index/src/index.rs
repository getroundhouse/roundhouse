use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{LinkedPicture, LinkedTest};

/// The mark can end there, or go on to say which part of a rule isn't confirmed, as "*Unconfirmed:* the copper." does.
pub const UNCONFIRMED: &str = "<em>Unconfirmed";

pub const NOT_BUILT: &str = "<em>Not built";

/// What ends a rule none of which is in the product yet. `*Not built:*` goes on to say which part of a rule isn't.
const WHOLLY_NOT_BUILT: &str = "<em>Not built.</em>";

#[derive(Serialize)]
pub struct Index {
    pub areas: Vec<Area>,
}

/// An area's file, or the file of a part of one: a feature of it, or a part of a feature.
#[derive(Serialize)]
pub struct Area {
    /// From `docs/spec/`, such as `chats.md`, or `chats/tool-calls.md` for a part of it.
    pub file: String,
    pub title: String,
    pub covers: String,
    pub sections: Vec<Section>,
    /// The files of its parts, in the order its file lists them, each in the folder named for this file.
    pub parts: Vec<Self>,
}

#[derive(Serialize)]
pub struct Section {
    /// `None` for what comes before the area's first heading.
    pub title: Option<String>,
    /// 2 for a heading under the area's title, and for what comes before the first heading.
    pub depth: u8,
    pub blocks: Vec<Block>,
}

/// Screens shown on their own, with their own captions, are a block with no words.
#[derive(Serialize)]
pub struct Block {
    /// The words in bold it starts with, as HTML.
    pub lead: Option<String>,
    /// The words in bold it starts with, as [`crate::slug()`] makes them, which a test names the rule by.
    pub slug: Option<String>,
    /// The tests that name it, once [`Index::link`] has put them here.
    pub tests: Vec<LinkedTest>,
    /// The pictures that name it, which its file doesn't show, once [`Index::link_pictures`] has put them here.
    pub pictures: Vec<LinkedPicture>,
    /// Without its screens and their captions.
    pub html: String,
    /// How many words that is, as the spec writes it.
    pub words: usize,
    /// How many times its words are marked *Unconfirmed*.
    pub unconfirmed: usize,
    pub not_built: bool,
    pub screens: Vec<Screen>,
    pub table: Option<Table>,
}

/// Each cell as HTML, without a paragraph around it.
#[derive(Serialize)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Serialize)]
pub struct Screen {
    pub name: ScreenName,
    /// From `docs/spec/`, whichever folder the file that shows it is in.
    pub image: String,
    pub alt: String,
    pub size: Option<Size>,
    pub caption: Option<String>,
    pub confirmation: Confirmation,
    /// Empty unless it's one of the gallery's sheets of the foundations.
    #[serde(skip_serializing_if = "Places::is_empty")]
    pub places: Places,
}

/// Where a sheet draws each name it shows: by the type that gives them, such as `look::Space`, as the
/// spec's table of them names it, then by each one's name, such as `Medium`.
pub type Places = BTreeMap<String, BTreeMap<String, Place>>;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// The image's name without its extension, which is the gallery's name for the screen.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct ScreenName(pub(crate) String);

impl ScreenName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Confirmation {
    Confirmed,
    Unconfirmed,
    /// Nothing says whether the owner has confirmed it.
    NoCaption,
}

impl Index {
    /// Every file of the spec: each area's, then each of its parts' with theirs after it.
    pub fn files(&self) -> impl Iterator<Item = &Area> {
        let mut files = Vec::new();
        for area in &self.areas {
            area.with_its_parts(&mut files);
        }
        files.into_iter()
    }

    pub(crate) fn file_mut(&mut self, file: &str) -> Option<&mut Area> {
        self.areas.iter_mut().find_map(|area| area.named_mut(file))
    }

    pub(crate) fn blocks_mut(&mut self) -> impl Iterator<Item = &mut Block> {
        let mut blocks = Vec::new();
        for area in &mut self.areas {
            area.blocks_mut(&mut blocks);
        }
        blocks.into_iter()
    }
}

impl Block {
    /// Whether it's a rule no test names, though one could. A rule starts with words in bold, and one that's wholly
    /// *Not built* has nothing to test yet.
    pub fn lacks_a_test(&self) -> bool {
        self.slug.is_some() && self.tests.is_empty() && !self.html.contains(WHOLLY_NOT_BUILT)
    }
}

impl Area {
    fn with_its_parts<'a>(&'a self, files: &mut Vec<&'a Self>) {
        files.push(self);
        for part in &self.parts {
            part.with_its_parts(files);
        }
    }

    fn named_mut(&mut self, file: &str) -> Option<&mut Self> {
        if self.file == file {
            return Some(self);
        }
        self.parts.iter_mut().find_map(|part| part.named_mut(file))
    }

    fn blocks_mut<'a>(&'a mut self, blocks: &mut Vec<&'a mut Block>) {
        blocks.extend(self.sections.iter_mut().flat_map(|section| &mut section.blocks));
        for part in &mut self.parts {
            part.blocks_mut(blocks);
        }
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.sections.iter().flat_map(|section| &section.blocks)
    }

    pub fn screens(&self) -> impl Iterator<Item = &Screen> {
        self.blocks().flat_map(|block| &block.screens)
    }

    /// How many words the file has, without its screens and their captions, which is what its limit counts.
    pub fn words(&self) -> usize {
        let headings = self.sections.iter().filter_map(|section| section.title.as_deref()).chain([&*self.title]);
        let headings: usize = headings.map(|heading| heading.split_whitespace().count()).sum();
        headings + self.blocks().map(|block| block.words).sum::<usize>()
    }
}
