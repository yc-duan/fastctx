//! The World's hands: `run`, the shell; `view`, for looking at files; the
//! writing core behind `edit`, `write` and `apply_patch`; and how what the
//! World tells a resident reads.

pub mod answer;
pub mod copy;
mod directory_page;
pub mod encoding;
pub mod files;
pub mod folders;
pub mod history;
pub mod image;
pub mod legacy_files;
pub mod lines;
pub mod media;
pub mod outline;
pub mod run;
mod spool;
mod text;
pub mod told;
pub mod town;
pub mod view;
pub mod write;
