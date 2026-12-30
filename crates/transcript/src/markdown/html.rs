//! Markdown hands raw HTML to the kit in one piece. Use its tokenizer to decode text and keep tags,
//! comments, scripts and attributes out of Find.

use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, StartTag, Tag, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

use super::ATOM;

pub(super) fn blocks(source: &str, emit: &mut dyn FnMut(&str)) {
    read(source, emit, false, &mut Quotes::default());
}

/// Inline tags arrive one at a time, with their words in separate Markdown nodes.
pub(super) fn inline(tag: &str, quotes: &mut Quotes) -> Option<char> {
    let mut character = None;
    read(tag, &mut |run| character = run.chars().next(), true, quotes);
    character
}

/// The kit alternates double and single quotation marks with each nested `<q>`.
#[derive(Default)]
pub(super) struct Quotes(usize);

impl Quotes {
    pub(super) fn mark(&mut self, opening: bool) -> Option<char> {
        if opening {
            self.0 += 1;
            Some(if self.0.is_multiple_of(2) { '‘' } else { '“' })
        } else {
            self.0 = self.0.checked_sub(1)?;
            Some(if self.0.is_multiple_of(2) { '”' } else { '’' })
        }
    }
}

fn read(source: &str, emit: &mut dyn FnMut(&str), inline: bool, quotes: &mut Quotes) {
    let mut input = BufferQueue::default();
    input.push_back(source.into());
    let sink = Html { emit, line: String::new(), images: 0, inline, quotes, mode: Mode::Text };
    let mut reader = Tokenizer::new(sink, TokenizerOpts::default());
    let _ = reader.feed(&mut input);
    reader.end();
}

struct Html<'a> {
    emit: &'a mut dyn FnMut(&str),
    line: String,
    images: usize,
    inline: bool,
    quotes: &'a mut Quotes,
    mode: Mode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Text,
    Hidden,
    PreStart,
    Pre,
}

impl Mode {
    fn pre(self) -> bool {
        matches!(self, Self::Pre | Self::PreStart)
    }
}

impl TokenSink for Html<'_> {
    type Handle = ();

    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => return self.tag(&tag),
            Token::CharacterTokens(text) if self.mode != Mode::Hidden => self.text(&text),
            Token::EOFToken => self.finish(),
            Token::NullCharacterToken => self.line.push(char::REPLACEMENT_CHARACTER),
            Token::CharacterTokens(_) | Token::CommentToken(_) | Token::DoctypeToken(_) | Token::ParseError(_) => {}
        }
        TokenSinkResult::Continue
    }
}

impl Html<'_> {
    fn tag(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let opening = tag.kind == StartTag;
        let name = tag.name.as_ref();
        match self.mode {
            Mode::PreStart => self.mode = Mode::Pre,
            Mode::Text | Mode::Pre | Mode::Hidden => {}
        }
        match name {
            "script" | "style" | "title" => {
                self.mode = if opening { Mode::Hidden } else { Mode::Text };
                if opening {
                    let mode = match name {
                        "script" => RawKind::ScriptData,
                        "title" => RawKind::Rcdata,
                        _ => RawKind::Rawtext,
                    };
                    return TokenSinkResult::RawData(mode);
                }
            }
            "pre" => {
                self.finish();
                self.mode = if opening { Mode::PreStart } else { Mode::Text };
            }
            "br" if opening => {
                if !self.mode.pre() {
                    self.trim_space();
                }
                self.line.push('\n');
            }
            "q" if !self.mode.pre() => self.line.extend(self.quotes.mark(opening)),
            "img" if opening && tag.attrs.iter().any(|attr| attr.name.local.as_ref() == "src") => {
                self.images += 1;
                self.line.push(ATOM);
            }
            "html" | "body" | "head" | "address" | "article" | "aside" | "blockquote" | "details" | "summary"
            | "dialog" | "div" | "dl" | "dt" | "dd" | "fieldset" | "figcaption" | "figure" | "footer" | "form"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header" | "hr" | "main" | "nav" | "ol" | "p" | "section"
            | "table" | "ul" | "li" | "td" | "th" => self.finish(),
            _ => {}
        }
        TokenSinkResult::Continue
    }

    fn text(&mut self, text: &str) {
        if self.mode.pre() {
            let first = self.mode == Mode::PreStart;
            self.mode = Mode::Pre;
            self.line.push_str(if first { text.trim_prefix('\n') } else { text });
            return;
        }
        for c in text.chars() {
            if c.is_ascii_whitespace() {
                if !self.line.is_empty() && !self.line.ends_with([' ', '\n']) {
                    self.line.push(' ');
                }
            } else {
                self.line.push(c);
            }
        }
    }

    fn trim_space(&mut self) {
        if self.line.ends_with(' ') {
            self.line.pop();
        }
    }

    fn finish(&mut self) {
        let line = if self.mode.pre() { &*self.line } else { self.line.trim_suffix(' ') };
        let line = if self.inline || (!self.mode.pre() && line == "\n") { line } else { line.trim_suffix('\n') };
        // An image-only block has no searchable leaf. Inline images still occupy a character.
        if !line.is_empty() && (self.inline || line.len() != self.images * ATOM.len_utf8()) {
            (self.emit)(line);
        }
        self.line.clear();
        self.images = 0;
    }
}
