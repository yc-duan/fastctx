mod answer;
use super::{TEXT_BYTES, root};
use crate::view::{self, LineWindow, Options};
use answer::Answer;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    file_path: Option<PathBuf>,
    files: Option<Vec<Range>>,
    offset: Option<u64>,
    limit: Option<u64>,
    character: Option<u64>,
    pages: Option<String>,
    pdf_mode: Option<String>,
    encoding: Option<String>,
    view: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Range {
    path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    character: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoding: Option<String>,
}

impl Range {
    fn first(&self) -> u64 {
        self.offset.unwrap_or(1)
    }

    fn lines(&self) -> Option<(u64, u64)> {
        if self.character.is_some() {
            return Some((self.first(), self.first()));
        }
        (self.offset.is_some() || self.limit.is_some())
            .then(|| (self.first(), self.first().saturating_add(self.limit.unwrap_or(u64::MAX) - 1)))
    }

    /// An explicit limit ends this request even if the file goes on.
    fn more(&mut self, lines: &LineWindow) -> bool {
        let next = self.first().saturating_add(lines.shown);
        self.offset = Some(next);
        self.limit = self.limit.map(|limit| limit.saturating_sub(lines.shown));
        self.character = lines.next_character;
        next <= lines.total && self.limit != Some(0)
    }
}

fn pages(input: &str) -> Result<(u64, u64), String> {
    let (a, b) = input.split_once('-').unwrap_or((input, input));
    let start = a.trim().parse::<u64>().map_err(|e| e.to_string())?;
    let end = b.trim().parse::<u64>().map_err(|e| e.to_string())?;
    if start == 0 || end < start {
        return Err("use pages like 2 or 2-5".into());
    }
    Ok((start, end))
}

fn hex(path: &Path, start: u64, limit: u64) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let pos = (start - 1).checked_mul(16).ok_or("offset too large")?;
    f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    let size = 16 * limit.min(2000);
    f.take(size + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
    let more = data.len() as u64 > size;
    data.truncate(size as usize);
    let mut out = String::new();
    for (i, line) in data.chunks(16).enumerate() {
        use std::fmt::Write;
        let _ = write!(out, "{:08x}  ", pos + i as u64 * 16);
        for b in line {
            let _ = write!(out, "{b:02x} ");
        }
        out.push('\n');
    }
    if more {
        out.push_str(&format!("\n(Partial: continue with offset={}.)", start + size / 16));
    } else if start == 1 && data.is_empty() {
        out.push_str("(Complete: empty file.)");
    } else {
        out.push_str("\n(Complete: reached end of file.)");
    }
    Ok(out)
}

pub(super) fn read(args: Request) -> Result<Vec<Value>, String> {
    let batch = args.files.is_some();
    let mut files = match (args.file_path, args.files) {
        (Some(path), None) => vec![Range {
            path,
            offset: args.offset,
            limit: args.limit,
            character: args.character,
            encoding: args.encoding,
        }],
        (None, Some(files))
            if (1..=32).contains(&files.len())
                && args.offset.is_none()
                && args.character.is_none()
                && args.pages.is_none()
                && args.encoding.is_none()
                && args.view.is_none()
                && args.pdf_mode.is_none() =>
        {
            files
        }
        _ => return Err("provide file_path or 1 to 32 files with their own ranges".into()),
    };
    let pages = args.pages.as_deref().map(self::pages).transpose()?;
    let image = match args.pdf_mode.as_deref().unwrap_or("text") {
        "image" => true,
        "text" => false,
        _ => return Err("pdf_mode must be text or image".into()),
    };
    for file in &mut files {
        file.limit = file.limit.or(args.limit);
        if file.first() == 0 || file.limit == Some(0) || args.limit == Some(0) || file.character == Some(0) {
            return Err("offset, limit and character start at 1".into());
        }
        file.path = root(Some(&file.path))?;
    }
    match args.view.as_deref().unwrap_or("auto") {
        "hex" => {
            let file = &files[0];
            if pages.is_some() || args.pdf_mode.is_some() || file.character.is_some() || file.encoding.is_some() {
                return Err("use hex with file_path, offset and limit only".into());
            }
            if !file.path.is_file() {
                return Err(format!("not a regular file: {}", file.path.display()));
            }
            let text = hex(&file.path, file.first(), file.limit.unwrap_or(2000))?;
            return Ok(vec![json!({"type":"text","text":text})]);
        }
        "auto" => {}
        _ => return Err("view must be auto or hex".into()),
    }
    read_pages(files, batch, pages, image)
}

fn read_pages(
    mut files: Vec<Range>,
    batch: bool,
    pages: Option<(u64, u64)>,
    image: bool,
) -> Result<Vec<Value>, String> {
    let mut answer = Answer::default();
    let reserve = fastctx_types::json_size(&files).map_err(|e| e.to_string())? + 256;
    if reserve > TEXT_BYTES / 2 {
        return Err("the paths are too long for one batch".into());
    }
    let mut room = TEXT_BYTES - reserve;
    let mut empty = false;
    let mut failed = 0;
    let total = files.len();
    for index in 0..total {
        if room < 1024 {
            return Ok(answer.finish(&answer::continuation(total, &files[index..], batch)?));
        }
        let file = &mut files[index];
        let options = Options {
            paged: true,
            lines: file.lines(),
            chars: file.character.map(|c| (c, u64::MAX)),
            pages,
            image,
            encoding: file.encoding.clone(),
            budget: room / 4,
            image_bytes: 2 * 1024 * 1024,
            ..Options::default()
        };
        let section = view::page(&file.path, &options).map_err(|e| e.to_string())?;
        if !batch && section.failed {
            return Err(section.text);
        }
        room = room.saturating_sub(section.text.len());
        answer.append(&section)?;
        if let Some(lines) = &section.lines {
            empty = lines.total == 0;
            if file.more(lines) {
                return Ok(answer.finish(&answer::continuation(total, &files[index..], batch)?));
            }
        } else if section.partial {
            if batch && !section.shown && index != 0 {
                return Ok(answer.finish(&answer::continuation(total, &files[index..], true)?));
            }
            return Ok(answer.finish("(Partial: use a smaller page selection.)"));
        } else if section.failed || !section.shown {
            if !batch {
                return Err(section.text);
            }
            failed += 1;
        }
    }
    let status = if failed > 0 {
        format!("(Complete: {total} entries processed, {failed} failed.)")
    } else if batch {
        format!("(Complete: {total} entries processed.)")
    } else if empty {
        "(Complete: empty file.)".into()
    } else {
        "(Complete: requested range shown.)".into()
    };
    Ok(answer.finish(&status))
}
