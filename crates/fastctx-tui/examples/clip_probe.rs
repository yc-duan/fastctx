//! What the terminal interface's clipboard reader gives on this computer:
//! a picture kept as a PNG file, nothing, out of reach over SSH, or why it
//! could not be read. For checking the reader against a display server
//! of the checker's own (`scripts/tui/clip_linux.sh`).
//!
//!   cargo run -p fastctx-tui --example clip_probe

use fastctx_tui::kit::clipboard::{Clipped, picture};

fn main() {
    match picture() {
        Clipped::Picture(path) => println!("picture {}", path.display()),
        Clipped::Nothing => println!("nothing"),
        Clipped::Remote => println!("remote"),
        Clipped::Not(why) => println!("not: {why}"),
    }
}
