//! A file, opened as its name says it is: one that reads as text by its
//! lines (`super::lines`), a picture drawn in the terminal (`picture.rs`),
//! anything else saved here or opened with this computer's program
//! (`other.rs`). Told by the name's ending alone, as the graphical interface
//! tells it (`gui/src/conversation/file-kind.ts`): nothing is read to decide.

pub mod keep;
pub mod other;
pub mod picture;
mod words;

use fastctx_types::access::Written;

pub use keep::{Held, Thing};
use other::OtherPage;
use picture::PicturePage;

use super::lines::LinesPage;
use crate::pages::Page;

/// How a file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Picture,
    Other,
}

/// The pictures the machines draw small for a viewer.
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// What only a program of its own shows: pages for a browser, documents,
/// archives, media, fonts, databases, models and compiled code.
const OTHER: &[&str] = &[
    "html",
    "htm",
    "xhtml",
    "pdf",
    "doc",
    "docx",
    "xls",
    "xlsx",
    "ppt",
    "pptx",
    "odt",
    "ods",
    "odp",
    "rtf",
    "pages",
    "numbers",
    "key",
    "zip",
    "7z",
    "rar",
    "tar",
    "gz",
    "tgz",
    "bz2",
    "xz",
    "zst",
    "lz4",
    "cab",
    "deb",
    "rpm",
    "dmg",
    "pkg",
    "msi",
    "msix",
    "appx",
    "apk",
    "aab",
    "ipa",
    "jar",
    "war",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "qcow2",
    "exe",
    "dll",
    "so",
    "dylib",
    "bin",
    "o",
    "obj",
    "a",
    "lib",
    "pdb",
    "class",
    "pyc",
    "pyo",
    "wasm",
    "node",
    "mp3",
    "wav",
    "flac",
    "ogg",
    "oga",
    "opus",
    "m4a",
    "aac",
    "wma",
    "mid",
    "midi",
    "mp4",
    "m4v",
    "mov",
    "avi",
    "mkv",
    "webm",
    "wmv",
    "flv",
    "3gp",
    "bmp",
    "tif",
    "tiff",
    "ico",
    "icns",
    "heic",
    "heif",
    "avif",
    "svg",
    "psd",
    "ai",
    "eps",
    "sketch",
    "fig",
    "xcf",
    "raw",
    "cr2",
    "nef",
    "dng",
    "ttf",
    "otf",
    "woff",
    "woff2",
    "eot",
    "sqlite",
    "sqlite3",
    "db",
    "mdb",
    "accdb",
    "parquet",
    "arrow",
    "feather",
    "avro",
    "orc",
    "h5",
    "hdf5",
    "npy",
    "npz",
    "mat",
    "pt",
    "pth",
    "onnx",
    "safetensors",
    "ckpt",
    "pkl",
    "pickle",
    "gguf",
    "tflite",
    "pb",
    "blend",
    "fbx",
    "stl",
    "step",
    "stp",
    "dwg",
    "dxf",
];

/// A file's own name, after the last slash of either kind.
pub fn leaf(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
}

pub fn kind(path: &str) -> Kind {
    let leaf = leaf(path);
    let ending = match leaf.rfind('.') {
        Some(dot) if dot > 0 => leaf[dot + 1..].to_lowercase(),
        _ => String::new(),
    };
    if PICTURES.contains(&ending.as_str()) {
        Kind::Picture
    } else if OTHER.contains(&ending.as_str()) {
        Kind::Other
    } else {
        Kind::Text
    }
}

/// The page for the file `path` on `machine`. `crumbs` end with its name, as
/// a page of its lines takes them.
pub fn page(mut crumbs: Vec<String>, machine: Written, path: String) -> Page {
    match kind(&path) {
        Kind::Text => Page::View(Box::new(LinesPage::file(crumbs, machine, path))),
        Kind::Picture => {
            crumbs.pop();
            Page::View(Box::new(PicturePage::new(crumbs, vec![Thing::file(machine, path)], 0)))
        }
        Kind::Other => {
            crumbs.pop();
            Page::View(Box::new(OtherPage::new(crumbs, Thing::file(machine, path))))
        }
    }
}

/// The page for the thing `at` of `things`: a picture among the pictures of
/// them, gone through together; anything else on its own.
pub fn things_page(crumbs: Vec<String>, things: Vec<Thing>, at: usize) -> Option<Page> {
    let chosen = things.get(at)?;
    if chosen.is_picture() {
        let index = things[..at].iter().filter(|thing| thing.is_picture()).count();
        let pictures: Vec<Thing> = things.into_iter().filter(Thing::is_picture).collect();
        Some(Page::View(Box::new(PicturePage::new(crumbs, pictures, index))))
    } else {
        Some(Page::View(Box::new(OtherPage::new(crumbs, chosen.clone()))))
    }
}
