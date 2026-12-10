//! A QR code drawn in the terminal: each cell is two of its modules, the
//! upper half in the cell's ink and the lower in its ground, dark on light
//! whatever the theme, inside a quiet zone, so that a phone reads it off
//! the screen.

use qrcodegen::{QrCode, QrCodeEcc};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// The light border around the code, in modules.
const QUIET: i32 = 2;

/// `text` as a QR code's lines; none where it does not fit a QR code.
pub fn lines(text: &str) -> Option<Vec<Line<'static>>> {
    let code = QrCode::encode_text(text, QrCodeEcc::Low).ok()?;
    let size = code.size();
    let dark = |x: i32, y: i32| (0..size).contains(&x) && (0..size).contains(&y) && code.get_module(x, y);
    let colour = |on: bool| if on { Color::Rgb(0, 0, 0) } else { Color::Rgb(255, 255, 255) };
    let mut lines = Vec::new();
    let mut y = -QUIET;
    while y < size + QUIET {
        let spans: Vec<Span<'static>> = (-QUIET..size + QUIET)
            .map(|x| Span::styled("▀", Style::default().fg(colour(dark(x, y))).bg(colour(dark(x, y + 1)))))
            .collect();
        lines.push(Line::from(spans));
        y += 2;
    }
    Some(lines)
}

/// How many cells wide the code of `text` is drawn.
pub fn width(text: &str) -> Option<usize> {
    QrCode::encode_text(text, QrCodeEcc::Low).ok().map(|code| (code.size() + 2 * QUIET) as usize)
}
