//! Plays a script against this computer's World on a screen kept in memory
//! (`fastctx_tui::script`), writing the screens it asks for:
//! `cargo run -p fastctx-tui --features preview --example drive -- <script>
//! <dir> [WIDTHxHEIGHT] [zh|en] [warm-black|ink-black|warm-white]
//! [truecolor|256|ansi16|mono]`.

use std::path::PathBuf;

use fastctx_tui::design::{Depth, Look, Theme};
use fastctx_tui::script::{Options, run};
use fastctx_tui::words::Lang;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let script = PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!("which script?"))?);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "shots".into()));
    let (mut width, mut height) = (120, 36);
    let mut lang = Lang::Zh;
    let mut theme = Theme::WarmBlack;
    let mut depth = Depth::TrueColor;
    for arg in args {
        match arg.as_str() {
            "zh" => lang = Lang::Zh,
            "en" => lang = Lang::En,
            "warm-black" => theme = Theme::WarmBlack,
            "ink-black" => theme = Theme::InkBlack,
            "warm-white" => theme = Theme::WarmWhite,
            "truecolor" => depth = Depth::TrueColor,
            "256" => depth = Depth::Ansi256,
            "ansi16" => depth = Depth::Ansi16,
            "mono" => depth = Depth::Mono,
            size => match size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                Some(size) => (width, height) = size,
                None => anyhow::bail!("{size} is neither a size, a language, a theme nor a depth"),
            },
        }
    }
    run(Options { script, out, width, height, lang, look: Look { depth, theme } })
}
