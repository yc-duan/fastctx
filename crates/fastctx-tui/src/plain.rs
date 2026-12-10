//! Plain letters in place of the drawing characters, for a terminal that
//! draws some of them two cells wide or has no glyph for them, as some do
//! for the characters whose width East Asian text leaves ambiguous. Every
//! screen is drawn as it is, then each such character is told by a letter
//! one cell wide.

use ratatui::buffer::Buffer;

/// Whether only plain letters are drawn: as `FASTCTX_ASCII` says where it is
/// set, else as chosen on this computer.
pub fn chosen() -> bool {
    match std::env::var("FASTCTX_ASCII") {
        Ok(asked) => matches!(asked.trim(), "1" | "true" | "yes" | "on"),
        Err(_) => crate::chosen::plain(),
    }
}

/// The plain letter for a drawing character; none for any other.
fn letter(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "•" | "●" => "*",
        "◦" | "○" | "◌" => "o",
        "└" | "├" | "│" | "▍" | "▌" | "▏" => "|",
        "─" | "━" | "╸" | "—" | "–" | "−" => "-",
        "▄" | "▀" => " ",
        "█" => "#",
        "▁" | "▂" | "▃" => "_",
        "▅" | "▆" | "▇" => "=",
        "›" | "→" => ">",
        "‹" | "←" => "<",
        "↑" => "^",
        "↓" => "v",
        "…" | "·" => ".",
        "×" => "x",
        "≈" => "~",
        "“" | "”" => "\"",
        "‘" | "’" => "'",
        _ => return None,
    })
}

/// Tells every drawing character in `buffer` by its plain letter.
pub fn letters(buffer: &mut Buffer) {
    let area = buffer.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if let Some(letter) = letter(cell.symbol()) {
                cell.set_symbol(letter);
            }
        }
    }
}
