use std::borrow::Cow;
use std::cell::OnceCell;
use std::rc::Rc;

use protocol::capability::calls::CallOutput;
use protocol::computer::CommandTold;
use protocol::event::{Denied, FileChange, Hunk};

use super::{Failure, McpOutput, first_line, in_the_background, returned, typed};

/// A client caches the MCP fields across frames. Find borrows the result for just one visit.
pub struct Prepared<'a> {
    pub source: Cow<'a, CallOutput>,
    text: Text<'a>,
    /// Read at most once, since it can hold all a command printed.
    told: OnceCell<Option<CommandTold>>,
}

enum Text<'a> {
    Plain(Cow<'a, str>),
    Excerpt(Cow<'a, str>),
    Mcp(McpOutput),
}

impl Prepared<'static> {
    pub fn owned(output: &CallOutput) -> Self {
        Self::new(Cow::Owned(output.clone()))
    }
}

impl<'a> Prepared<'a> {
    pub fn new(source: Cow<'a, CallOutput>) -> Self {
        let text = match &source {
            Cow::Owned(CallOutput::Mcp { content, structured, .. })
            | Cow::Borrowed(CallOutput::Mcp { content, structured, .. }) => {
                Text::Mcp(McpOutput::new(content, structured.as_ref()))
            }
            Cow::Borrowed(output) => Text::Plain(typed::text(output)),
            Cow::Owned(output) => Text::Plain(Cow::Owned(typed::output(output))),
        };
        Self { source, text, told: OnceCell::new() }
    }

    pub fn excerpt(output: &'a CallOutput, text: Cow<'a, str>) -> Self {
        Self { source: Cow::Borrowed(output), text: Text::Excerpt(text), told: OnceCell::new() }
    }

    pub fn text(&self) -> &str {
        match &self.text {
            Text::Plain(text) | Text::Excerpt(text) => text,
            Text::Mcp(output) => output.text(),
        }
    }

    fn command_told(&self) -> Option<&CommandTold> {
        let text = match &self.text {
            // The structured value is the same again.
            Text::Mcp(output) => output.blocks().next().map_or("", |(text, _)| text),
            Text::Plain(text) | Text::Excerpt(text) => text,
        };
        self.told.get_or_init(|| serde_json::from_str(text).ok()).as_ref()
    }
}

/// Images are attachments while searching and ready to display while drawing.
pub struct Answer<'a, Image> {
    pub is_error: bool,
    pub structured_open: bool,
    prepared: Rc<Prepared<'a>>,
    pub images: Vec<Image>,
    denied: Option<Denied>,
}

pub enum Outcome<'a> {
    Ran(&'a str),
    Failed(Failure<'a>),
    Denied(&'a Denied),
}

impl<'a, Image> Answer<'a, Image> {
    pub(super) fn new(
        is_error: bool,
        denied: Option<&Denied>,
        structured_open: bool,
        prepared: Rc<Prepared<'a>>,
        images: Vec<Image>,
    ) -> Self {
        Self { is_error, structured_open, prepared, images, denied: denied.cloned() }
    }

    pub fn encrypted(&self) -> bool {
        matches!(self.output(), CallOutput::Encrypted)
    }

    pub fn output(&self) -> &CallOutput {
        &self.prepared.source
    }

    pub fn mcp(&self) -> Option<&McpOutput> {
        if let Text::Mcp(output) = &self.prepared.text { Some(output) } else { None }
    }

    /// Only for an answer to one of [`protocol::computer::CommandToolName`]'s tools.
    pub(super) fn command_told(&self) -> Option<&CommandTold> {
        self.prepared.command_told()
    }

    pub(crate) fn is_excerpt(&self) -> bool {
        matches!(self.prepared.text, Text::Excerpt(_))
    }

    pub fn outcome(&self) -> Outcome<'_> {
        match (&self.denied, self.is_error) {
            (Some(denied), _) => Outcome::Denied(denied),
            (None, true) => Outcome::Failed(Failure::read(self.prepared.text(), self.output())),
            (None, false) => Outcome::Ran(self.prepared.text()),
        }
    }

    pub fn failure(&self) -> Option<Failure<'_>> {
        if let Outcome::Failed(failure) = self.outcome() { Some(failure) } else { None }
    }

    /// The failure's label goes on the line under the call.
    pub fn shown(&self) -> &str {
        self.failure().map_or(self.prepared.text(), |failure| failure.output)
    }

    pub fn success(&self) -> Option<&str> {
        if let Outcome::Ran(text) = self.outcome() { Some(text) } else { None }
    }

    pub fn images(&self) -> &[Image] {
        if self.success().is_some() { &self.images } else { &[] }
    }

    pub fn text_beside_images(&self) -> Option<&str> {
        if self.images().is_empty() { Some(self.shown()) } else { self.details() }
    }

    pub fn in_the_background(&self) -> bool {
        in_the_background(self.output())
    }

    pub fn found(&self) -> Option<super::Found<'_>> {
        Some(super::Found::of(self.success()?, self.output()))
    }

    pub fn results(&self) -> Option<super::Results<'_>> {
        Some(super::Results::of(self.success()?, self.output()))
    }

    pub fn prose(&self) -> Option<&str> {
        self.success().filter(|text| !text.trim().is_empty())
    }

    pub fn details(&self) -> Option<&str> {
        let text = self.shown();
        shows_output(text, self.is_excerpt()).then_some(text)
    }

    pub fn advice(&self) -> Option<&str> {
        self.prose().map(str::trim)
    }

    pub fn printed(&self) -> Option<&str> {
        self.came_back().then(|| self.shown())
    }

    pub fn came_back(&self) -> bool {
        self.denied.is_none()
    }

    pub fn hunks(&self) -> Option<&[Hunk]> {
        let FileChange::Changed { hunks } = returned::change_of(self.output())? else { return None };
        (!hunks.is_empty()).then_some(hunks.as_slice())
    }
}

pub fn said(denied: &Denied) -> Option<&str> {
    denied.said.as_deref().map(str::trim).filter(|said| !said.is_empty()).map(first_line)
}

/// A Find passage can consist entirely of matched whitespace.
pub fn shows_output(text: &str, excerpt: bool) -> bool {
    excerpt || !text.trim().is_empty()
}
