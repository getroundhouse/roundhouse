use std::borrow::Cow;
use std::rc::Rc;

pub(in crate::rows) use ::transcript::calls::Outcome;
use ::transcript::calls::Prepared;
use protocol::client::reader::Item;
use protocol::event::ContentBlock;
use protocol::model::Seq;

use crate::attachments::Carried;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::Model;

pub(in crate::rows) type Answer<'a> = ::transcript::calls::Answer<'a, Carried>;

pub(in crate::rows) enum Reply<'a> {
    Nothing,
    Result(Answer<'a>),
    Dropped,
}

impl<'a> Reply<'a> {
    /// A result stands even if the call was dropped before it arrived.
    pub(super) fn linked(item: &'a Item, m: &Model, key: &ItemKey, excerpt: Option<&str>) -> Self {
        let answer = Answer::for_item(
            item,
            m.folds.is_open(key, Fold::Structured),
            |source, output| {
                if let Some(text) = excerpt {
                    Rc::new(Prepared::excerpt(output, Cow::Owned(text.to_owned())))
                } else {
                    m.outputs.of(item.order.id, source, output)
                }
            },
            |image| Carried::of(m, image),
        );
        match answer {
            Some(answer) => Self::Result(answer),
            None if item.dropped.is_some() => Self::Dropped,
            None => Self::Nothing,
        }
    }

    pub(in crate::rows) fn result(&self) -> Option<&Answer<'a>> {
        if let Reply::Result(answer) = self { Some(answer) } else { None }
    }
}

impl Reply<'static> {
    /// A working subagent's latest result comes from a temporary block in its record.
    pub(super) fn of(block: &ContentBlock, m: &Model, seq: Seq, key: &ItemKey) -> Self {
        Answer::from_block(
            block,
            m.folds.is_open(key, Fold::Structured),
            |id, output| m.outputs.lately(seq, id, output),
            |image| Carried::of(m, image),
        )
        .map_or(Self::Nothing, Self::Result)
    }
}
