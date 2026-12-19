//! Keep the account watch alive while the reader is open. A refresh
//! that changes its collection can then withdraw the text immediately.
use super::{Act, Ctx, Entry, Memories, Menu, Over};
use crate::{
    kit::panel::Item,
    pages::{Page, talk},
    places::reading::ReadPage,
    who,
};
use fastctx_types::Address;
use std::fmt::Write;

impl Memories {
    pub(super) fn paper(&mut self, ctx: &Ctx) -> Act {
        let Some(entry) = self.selected() else { return Act::Stay };
        let mut text = entry.text.clone();
        if !entry.evidence.is_empty() {
            let _ = writeln!(text, "\n\n## {}", ctx.words.pick("原话与出处", "Quotes and sources"));
            for (n, proof) in entry.evidence.iter().enumerate() {
                let _ = writeln!(text, "\n[{}] {} · {}\n", n + 1, proof.at.strftime("%Y-%m-%d"), proof.source());
                for line in proof.quote.lines() {
                    let _ = writeln!(text, "> {line}");
                }
            }
        }
        let mut crumbs = self.crumbs.clone();
        crumbs.push(entry.title.clone());
        self.document = Some(ReadPage::new(crumbs, "memory.md", &text));
        Act::Stay
    }

    pub(super) fn places(&mut self, ctx: &Ctx) -> Act {
        let Some(Entry { evidence, .. }) = self.selected() else { return Act::Stay };
        let mut addresses = Vec::new();
        for proof in evidence {
            if let Some(address) = &proof.address
                && !addresses.contains(address)
            {
                addresses.push(address.clone());
            }
        }
        let w = &ctx.words;
        match addresses.as_slice() {
            [] => self.said = Some((w.pick("没有可打开的原对话", "No conversation to open").into(), false)),
            [one] => return self.visit(ctx, one),
            _ => {
                let items = addresses
                    .into_iter()
                    .map(|address| {
                        let caption = format!("{} · {}", address.machine, address.resident);
                        Item::new(caption, address)
                    })
                    .collect();
                self.form = Some(Over::Sources(Menu::new(w.pick("原对话", "Source conversations"), items).finding()));
            }
        }
        Act::Stay
    }

    pub(super) fn visit(&mut self, ctx: &Ctx, address: &Address) -> Act {
        if ctx.conversations
            && let Some(resident) = who::standing(ctx, address)
        {
            let here = ctx.world.as_ref().map(|world| world.here.clone());
            return Act::Push(Page::Talk(Box::new(talk::TalkPage::new(resident.clone(), None, here))));
        }
        self.said = Some((ctx.words.pick("原对话暂不可用", "Source unavailable").into(), true));
        Act::Stay
    }
}
