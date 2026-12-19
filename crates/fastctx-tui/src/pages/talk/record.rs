//! The summary occupies space between real items. Its arrival cannot
//! change a search result or what a key under the reading caret acts on.

use super::{TalkPage, Watching};
use crate::{app::Ctx, design::Role, pages::quiet, paint, text};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
};

impl TalkPage {
    pub(super) fn draw_record(&mut self, ctx: &Ctx, buffer: &mut Buffer, body: Rect) {
        let (words, look) = (&ctx.words, &ctx.look);
        let (edge, inner) = (body.x + 2, body.width.saturating_sub(2));
        let width = body.width as usize;
        let blocks = self.transcript.blocks(ctx, width);
        let height = body.height as usize;
        let summary = self
            .summary
            .as_ref()
            .filter(|_| self.gone.is_none())
            .and_then(|update| update.visible(ctx, &self.address))
            .filter(|publication| publication.brief.is_some())
            .and_then(|publication| {
                self.transcript
                    .plan_position(publication.at)
                    .map(|index| (index, crate::plan_brief::lines(ctx, publication, inner as usize)))
            });
        let position = summary.as_ref().map(|(index, lines)| (*index, lines.len() + 1));
        let before = if self.last_summary != position && self.last_width == width {
            self.cursor.and_then(|i| self.rows(i)).map(|(first, _)| first)
        } else {
            None
        };
        self.last_summary = position;
        self.laid.clear();
        let mut total = 0;
        let mut summary_at = None;
        for (index, block) in blocks.iter().enumerate() {
            if let Some((_, size)) = position.filter(|&(at, _)| at == index) {
                summary_at = Some(total + 1);
                total += size;
            }
            let rows = block.lines.len() + usize::from(block.blank);
            self.laid.push((total, rows, block.blank));
            total += rows;
        }
        if let Some((_, size)) = position.filter(|&(at, _)| at == blocks.len()) {
            summary_at = Some(total + 1);
            total += size;
        }
        if let (Some(previous), Some((current, _)), Some(top)) =
            (before, self.cursor.and_then(|i| self.rows(i)), self.top)
        {
            self.top = Some((top + current).saturating_sub(previous));
        }
        self.last_total = total;
        self.last_height = height;
        self.last_width = width;
        let bottom_top = total.saturating_sub(height);
        let top = self.top.map_or(bottom_top, |top| top.min(bottom_top));
        if let (Some(at), Some((_, lines))) = (summary_at, summary) {
            for (index, line) in lines.iter().enumerate() {
                let row = at + index;
                if (top..top + height).contains(&row) {
                    paint::line(buffer, edge, body.y + (row - top) as u16, inner, line, &Line::default(), false, look);
                }
            }
        }
        // Only the items in view are drawn, from the first that reaches it.
        let first = self.laid.partition_point(|(start, _, _)| *start <= top).saturating_sub(1);
        for (index, block) in blocks.iter().enumerate().skip(first) {
            let (start, _, blank) = self.laid[index];
            if start >= top + height {
                break;
            }
            let caret = self.cursor == Some(index);
            for (offset, line) in block.lines.iter().enumerate() {
                let row = start + usize::from(blank) + offset;
                if row < top || row >= top + height {
                    continue;
                }
                let y = body.y + (row - top) as u16;
                paint::line(buffer, body.x, y, body.width, line, &Line::default(), false, look);
                // The item the keys are on: its ground filled, the block
                // the user's words stand on with it.
                if caret {
                    paint::told(buffer, Rect::new(body.x, y, body.width, 1), look, Role::Bubble);
                }
            }
        }
        if blocks.iter().all(|block| block.lines.is_empty()) {
            let waiting = match &self.watching {
                Watching::Starting => words.opening_session(),
                _ => words.nothing_said_yet(),
            };
            paint::line(buffer, edge, body.y, inner, &quiet(ctx, waiting), &Line::default(), false, look);
        }
        if top < bottom_top {
            let more = Line::from(Span::styled(words.more_below(), look.text(Role::Faint)));
            let x = body.right().saturating_sub(text::line_width(&more) as u16);
            paint::line(buffer, x, body.bottom().saturating_sub(1), body.width, &more, &Line::default(), false, look);
        }
    }
}
