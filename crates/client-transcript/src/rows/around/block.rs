use ::transcript::calls::typed;
use client_core::calls::directed;
use gpui_kit::SharedString;
use protocol::capability::calls::Call;
use protocol::client::reader::{Field, Item};
use protocol::event::ContentBlock;
use protocol::model::{Seq, ToolUseId};

use super::{Answer, BlockAround, Names, Reply, Subagent, TextHere};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::{Directed, DirectedKind, Model};

impl<'a> BlockAround<'a> {
    pub(in super::super) fn read(
        m: &Model,
        seq: Seq,
        block: &ContentBlock,
        key: ItemKey,
        item: Option<&'a Item>,
    ) -> Self {
        let fold = Fold::of(block);
        let group = item.and_then(|item| m.call_groups.member(item)).map(|member| {
            let open = m.folds.is_open(&member.key(), Fold::Calls);
            (member, open)
        });
        let open = m.folds.is_open(&key, fold);
        let excerpt = item.and_then(|item| m.matched_output(item));
        let collapsed = matches!(group, Some((_, false)));
        let reply = item
            .filter(|item| !collapsed && item.paired.is_none())
            .map_or(Reply::Nothing, |item| Reply::linked(item, m, &key, excerpt));
        let server = if let ContentBlock::Call { call, .. } = block { typed::server(call) } else { None };
        let server = server.map(|server| SharedString::from(m.tool_servers.shown(server).to_string()));
        let partial = item.is_some_and(|item| item.partials.iter().any(|part| part.field == Field::Body));
        let mut drawing = Self {
            position: 0,
            excerpt: excerpt.is_some(),
            chunked: excerpt.is_some() || item.is_some_and(::transcript::chunked),
            text: if partial { TextHere::Start } else { TextHere::Whole },
            background: item.and_then(|item| item.background.clone()),
            key,
            group,
            fold,
            open,
            reply,
            subagent: None,
            names: None,
            server,
            proposal: None,
            directed: None,
            unheard_from: None,
        };
        if !collapsed && let ContentBlock::Call { id, call } = block {
            drawing.directed = directed_to(m, seq, id, call, &drawing.reply);
            drawing.subagent = matches!(call, Call::Subagent(_)).then(|| Subagent::read(m, seq, id, open, item));
            drawing.names = Names::read(m, call);
            drawing.proposal = m.proposals.get(id).cloned();
        }
        drawing
    }
}

fn directed_to(m: &Model, seq: Seq, id: &ToolUseId, call: &Call, reply: &Reply) -> Option<Directed> {
    let target = directed(call, reply.result().and_then(Answer::success));
    match target {
        Some((subject, action)) => {
            m.live_chip(seq, &subject).map(|chip| Directed { chip, kind: DirectedKind::Action(action) })
        }
        None => m.started(seq, id),
    }
}
