//! Each projected line has a small index entry. Its UTF-8 body is written
//! once, without a header, since late user input can split a speaker's run.

use fastctx_types::ResidentId;
use std::borrow::Cow;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};

struct Line {
    order: usize,
    speaker: Cow<'static, str>,
    start: u64,
    length: u64,
    tool: bool,
}

pub(super) struct Projection<W: Write> {
    body: BufWriter<W>,
    size: u64,
    lines: Vec<Line>,
    late: bool,
}

pub(super) struct Document<R> {
    body: R,
    lines: Vec<Line>,
}

impl<W: Write> Projection<W> {
    pub fn new(body: BufWriter<W>) -> Self {
        Self { body, size: 0, lines: Vec::new(), late: false }
    }

    pub fn add(&mut self, order: usize, speaker: Cow<'static, str>, text: &str, tool: bool) -> io::Result<()> {
        if self.lines.last().is_some_and(|last| order < last.order) {
            self.late = true;
        }
        self.body.write_all(text.as_bytes())?;
        let length = text.len() as u64;
        self.lines.push(Line { order, speaker, start: self.size, length, tool });
        self.size += length;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<Document<W>> {
        if self.late {
            self.lines.sort_unstable_by_key(|line| line.order);
        }
        Ok(Document { body: self.body.into_inner().map_err(|e| e.into_error())?, lines: self.lines })
    }
}

impl<R: Read + Seek> Document<R> {
    pub fn text(self, resident: &ResidentId) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.write_to(resident, &mut bytes)?;
        String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    pub fn write_to(self, resident: &ResidentId, output: impl Write) -> io::Result<()> {
        let mut body = BufReader::with_capacity(128 << 10, self.body);
        let mut output = BufWriter::with_capacity(128 << 10, output);
        write!(output, "# {resident}")?;
        let mut speaker = Cow::Borrowed("");
        let mut list = false;
        let mut offset = None;
        for line in self.lines {
            if speaker != line.speaker {
                speaker = line.speaker;
                write!(output, "\n\n## {speaker}")?;
                list = false;
            }
            output.write_all(if list && line.tool { b"\n" } else { b"\n\n" })?;
            if offset != Some(line.start) {
                body.seek(SeekFrom::Start(line.start))?;
            }
            if io::copy(&mut body.by_ref().take(line.length), &mut output)? != line.length {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            offset = Some(line.start + line.length);
            list = line.tool;
        }
        writeln!(output)?;
        output.flush()
    }
}
