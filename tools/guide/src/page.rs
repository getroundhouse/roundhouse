use std::fmt;

use markdown::mdast::{Heading as HeadingNode, Node, Yaml};
use markdown::{Constructs, ParseOptions};

use crate::error::{Error, NotDrawn};
use crate::slug::{Slug, Slugs};
use crate::source::{GUIDE_DIR, RepoPath};

/// Its path from the guide's directory without its `.md`, with forward slashes, such as `reference/chats`. One is made
/// only from a file found in the guide, or a link resolved to one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PagePath(String);

impl PagePath {
    /// The page the guide opens on.
    pub(crate) fn contents() -> Self {
        Self("README".to_string())
    }

    pub(crate) fn at(file: &RepoPath) -> Option<Self> {
        let page = file.as_str().strip_prefix(GUIDE_DIR)?.strip_prefix('/')?.strip_suffix(".md")?;
        // A file named only `.md` has no name to be published under, in the guide's directory or in one inside it.
        (!page.is_empty() && !page.ends_with('/')).then(|| Self(page.to_string()))
    }

    pub(crate) fn file(&self) -> RepoPath {
        RepoPath::of(&[GUIDE_DIR, &self.to_string()])
    }

    /// The directory the page is published as, relative to the guide's directory: none for the page the guide opens
    /// on, and `reference/chats/` for `reference/chats.md`, so a page with pages under it is their directory's index.
    pub(crate) fn dir(&self) -> String {
        if *self == Self::contents() { String::new() } else { format!("{}/", self.0) }
    }

    /// The way from the page's directory up to the guide's, such as `../../`, so every link a page makes is relative
    /// and the site can be served from any address.
    pub(crate) fn up(&self) -> String {
        let depth = self.dir().matches('/').count();
        if depth == 0 { "./".to_string() } else { "../".repeat(depth) }
    }

    pub(crate) fn href(&self, to: &Self) -> String {
        format!("{}{}", self.up(), to.dir())
    }
}

impl fmt::Display for PagePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.md", self.0)
    }
}

/// The front matter that keeps a page off the site, such as one for a feature that isn't built yet. No other front
/// matter is drawn.
const NOT_PUBLISHED: &str = "published: false";

pub(crate) struct Page {
    pub(crate) path: PagePath,
    /// Whether the site has it. One that isn't is drawn, so what it links to and shows is checked, and not written.
    pub(crate) published: bool,
    pub(crate) title: String,
    /// Its first paragraph, for a search engine or a link's preview.
    pub(crate) summary: String,
    pub(crate) root: Node,
    /// Every heading, in the order the page has them. The first is its title, and there's no other `# ` heading.
    pub(crate) headings: Vec<Heading>,
}

pub(crate) struct Heading {
    pub(crate) depth: u8,
    pub(crate) text: String,
    pub(crate) slug: Slug,
}

impl Page {
    pub(crate) fn parse(path: PagePath, text: &str) -> Result<Self, Error> {
        // The parser panics on some texts, as the comment on it in the workspace's manifest says.
        let root = match std::panic::catch_unwind(|| markdown::to_mdast(text, &options())) {
            Ok(Ok(root)) => root,
            Ok(Err(message)) => return Err(Error::Markdown { page: path, message: message.to_string() }),
            Err(_) => return Err(Error::Markdown { page: path, message: "the parser panicked".to_string() }),
        };
        let all = root.children().map_or(&[][..], Vec::as_slice);
        let (published, blocks) = match all.split_first() {
            Some((Node::Yaml(Yaml { value, .. }), rest)) if value.trim() == NOT_PUBLISHED => (false, rest),
            Some((Node::Yaml(_) | Node::Toml(_), _)) => {
                return Err(Error::Unsupported { page: path, what: NotDrawn::FrontMatter });
            }
            _ => (true, all),
        };
        let Some(Node::Heading(HeadingNode { depth: 1, children: title, .. })) = blocks.first() else {
            return Err(Error::NoTitle(path));
        };
        let title = plain_all(title);
        let mut headings = Vec::new();
        collect_headings(&root, &mut Slugs::default(), &mut headings);
        let not_drawn = if headings.iter().skip(1).any(|heading| heading.depth == 1) {
            Some(NotDrawn::SecondTitle)
        } else if headings.iter().any(|heading| heading.slug.is_empty()) {
            Some(NotDrawn::HeadingWithoutWords)
        } else {
            None
        };
        if let Some(what) = not_drawn {
            return Err(Error::Unsupported { page: path, what });
        }
        let summary = blocks.iter().find(|block| matches!(block, Node::Paragraph(_))).map_or_default(plain);
        Ok(Self { path, published, title, summary, root, headings })
    }

    pub(crate) fn has_heading(&self, fragment: &str) -> bool {
        self.headings.iter().any(|heading| heading.slug.as_str() == fragment)
    }
}

/// GitHub's Markdown, with front matter, so a page can say it isn't published.
fn options() -> ParseOptions {
    ParseOptions { constructs: Constructs { frontmatter: true, ..Constructs::gfm() }, ..ParseOptions::gfm() }
}

fn collect_headings(node: &Node, slugs: &mut Slugs, found: &mut Vec<Heading>) {
    if let Node::Heading(heading) = node {
        let text = plain_all(&heading.children);
        found.push(Heading { depth: heading.depth, slug: slugs.next(&text), text });
        return;
    }
    for child in node.children().into_iter().flatten() {
        collect_headings(child, slugs, found);
    }
}

pub(crate) fn plain(node: &Node) -> String {
    if let Node::Text(text) = node {
        return text.value.replace('\n', " ");
    }
    if let Node::InlineCode(code) = node {
        return code.value.clone();
    }
    if let Node::Image(image) = node {
        return image.alt.clone();
    }
    if let Node::Break(_) = node {
        return " ".to_string();
    }
    node.children().map_or_default(|children| plain_all(children))
}

pub(crate) fn plain_all(nodes: &[Node]) -> String {
    nodes.iter().map(plain).collect()
}
