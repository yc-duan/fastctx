//! How much of something is used, as a bar of cells: full ones for the part
//! used, faint ones for what is left; near its end and past it, in the
//! colours that warn.

use ratatui::text::Span;

use crate::app::Ctx;
use crate::design::Role;

/// A bar `cells` wide for `part` of the whole (1.0 is all of it).
pub fn bar(ctx: &Ctx, part: f64, cells: usize) -> Vec<Span<'static>> {
    let look = &ctx.look;
    let part = if part.is_finite() { part.max(0.0) } else { 0.0 };
    let full = ((part.min(1.0) * cells as f64).round() as usize).min(cells);
    // Anything used at all shows a cell.
    let full = if part > 0.0 { full.max(1) } else { full };
    let role = if part >= 1.0 {
        Role::Wrong
    } else if part >= 0.9 {
        Role::Caution
    } else {
        Role::Accent
    };
    vec![
        Span::styled("█".repeat(full), look.text(role)),
        Span::styled("░".repeat(cells - full), look.text(Role::Faint)),
    ]
}
