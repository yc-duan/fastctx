//! Pack one ordered answer. A range resumes at the first unreported
//! character, even when one line is larger than the entire text allowance.

use super::Range;
use crate::view::Section;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Answer {
    blocks: Vec<Value>,
    text: String,
    images: usize,
}

impl Answer {
    pub(super) fn append(&mut self, section: &Section) -> Result<(), String> {
        let mut rest = section.text.as_str();
        for picture in &section.pictures {
            let (note, tail) = rest.split_once("\x1b]1337;File=inline=1;size=").ok_or("missing image in view")?;
            let (_, tail) = tail.split_once(':').ok_or("invalid image in view")?;
            let (data, tail) = tail.split_once('\x07').ok_or("incomplete image in view")?;
            self.images += data.len();
            if self.images > 6 * 1024 * 1024 {
                return Err("too many images; read fewer pages at once".into());
            }
            self.text.push_str(note);
            self.flush();
            self.blocks.push(json!({"type":"image","mimeType":picture.mime,"data":data}));
            rest = tail;
        }
        self.text.push_str(rest);
        Ok(())
    }

    fn flush(&mut self) {
        if !self.text.trim().is_empty() {
            self.blocks.push(json!({"type":"text","text":std::mem::take(&mut self.text)}));
        }
    }

    pub(super) fn finish(mut self, status: &str) -> Vec<Value> {
        self.text.push('\n');
        self.text.push_str(status);
        self.flush();
        self.blocks
    }
}

pub(super) fn continuation(total: usize, pending: &[Range], batch: bool) -> Result<String, String> {
    if batch {
        let files = serde_json::to_string(pending).map_err(|e| e.to_string())?;
        let processed = total - pending.len();
        Ok(format!("(Partial: {processed} of {total} entries processed. Continue with files={files}.)"))
    } else {
        let row = &pending[0];
        let mut more = format!("offset={}", row.first());
        if let Some(limit) = row.limit {
            more.push_str(&format!(", limit={limit}"));
        }
        if let Some(first) = row.character {
            more.push_str(&format!(", character={first}"));
        }
        Ok(format!("(Partial: continue with {more}.)"))
    }
}
