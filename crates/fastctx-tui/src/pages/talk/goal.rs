//! The conversation's goal on its page: a line above the place to type
//! while one goes on or waits, saying how it stands. The goal's own page
//! (`places::side::goal`) is where it is read whole and changed.

use std::time::Duration;

use fastctx_types::access::Written;
use fastctx_types::goals::{self, Status};
use ratatui::text::{Line, Span};

use super::TalkPage;
use crate::app::Ctx;
use crate::design::Role;
use crate::paint::Row;
use crate::places::side::goal::{paused, status};
use crate::text;
use crate::view::Sub;

/// The goal as it stands, told as it changes.
pub(super) struct Told(Box<goals::View>);

impl TalkPage {
    /// Follows the goal of a conversation the World holds.
    pub(super) fn goal_sub(&self, ctx: &Ctx) -> Option<Sub> {
        if !self.held_by_world || self.gone.is_some() {
            return None;
        }
        let resident = self.address.resident.clone();
        let machine = Written::from(&self.address.machine);
        let account = self.beside(ctx).working_for(ctx);
        Some(Sub::new(format!("goal:{}", self.round), move |world, tell| async move {
            loop {
                if let Ok((mut watch, first)) =
                    world.watch_goal(resident.clone(), Some(machine.clone()), account.clone()).await
                {
                    if !tell.tell(Told(Box::new(first))) {
                        return;
                    }
                    while let Ok(Some(view)) = watch.next().await {
                        if !tell.tell(Told(Box::new(view))) {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(15)).await;
            }
        }))
    }

    pub(super) fn goal_told(&mut self, told: Told) {
        self.goal = Some(told.0);
    }

    /// The goal's line: nothing where there is none, or it is done.
    pub(super) fn goal_row(&self, ctx: &Ctx) -> Option<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let view = self.goal.as_ref()?;
        let goal = view.goal.as_ref()?;
        let status = status(view).filter(|status| *status != Status::Complete)?;
        let (mark, role) = match status {
            Status::Active => (Span::styled("◎  ", look.faded(Role::Alive, ctx.breath)), Role::Text),
            Status::Blocked => (Span::styled("▲  ", look.text(Role::Caution)), Role::Muted),
            _ => (Span::styled("◌  ", look.text(Role::Caution)), Role::Muted),
        };
        let left = Line::from(vec![
            mark,
            Span::styled(format!("{}  ", words.goal_title()), look.text(Role::Muted)),
            Span::styled(text::first_line(&goal.objective), look.text(role)),
        ]);
        let said = match status {
            Status::Paused => format!("{} · {}", words.goal_state(status), paused(ctx, view)),
            _ if goal.standing => format!("{} · {}", words.goal_state(status), words.goal_standing_goal()),
            _ => words.goal_state(status).to_string(),
        };
        Some(Row::new(left).right(Line::from(Span::styled(said, look.text(Role::Faint)))))
    }
}
