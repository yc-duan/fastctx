//! The terminal interface itself, run from a development build without
//! being put in place as a World's program: what `fastctx ui` shows, for the
//! World this build's home holds.
//!
//!   cargo run -p fastctx-tui --example live

fn main() -> anyhow::Result<()> {
    fastctx_tui::run()
}
