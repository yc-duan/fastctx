//! Server-sent events, as an MCP server sends its messages on a response or
//! a stream it keeps open (the HTML living standard's event stream format).

use super::http::Response;
use fastctx_types::mcp_message::MAX_LINE;

/// One event dispatched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Event {
    /// Its type; `message` where the stream named none.
    pub kind: String,
    pub data: String,
    pub id: Option<String>,
}

/// The events of a response, read as they come.
pub struct Events {
    response: Response,
    buffer: Vec<u8>,
    /// Where the next line starts in `buffer`.
    start: usize,
    kind: String,
    data: Vec<String>,
    id: Option<String>,
    last_id: Option<String>,
    /// How many milliseconds the stream asked a reconnection to wait.
    pub retry: Option<u64>,
    /// Whether the stream was found malformed, an event too long or not
    /// text: taken up again, it would only say the same.
    pub spoiled: bool,
}

impl Events {
    pub fn new(response: Response) -> Self {
        Self {
            response,
            buffer: Vec::new(),
            start: 0,
            kind: String::new(),
            data: Vec::new(),
            id: None,
            last_id: None,
            retry: None,
            spoiled: false,
        }
    }

    /// The events of `response`, a stream taken up again after `before`'s:
    /// its last event id and its wait carry on.
    pub fn after(response: Response, before: &Events) -> Self {
        let mut events = Self::new(response);
        events.id.clone_from(&before.last_id);
        events.last_id.clone_from(&before.last_id);
        events.retry = before.retry;
        events
    }

    /// The id of the last event that named one, to resume after.
    pub fn last_id(&self) -> Option<&str> {
        self.last_id.as_deref()
    }

    /// The next event; none once the stream ends. An event the stream left
    /// unfinished at its end is not one.
    pub async fn next(&mut self) -> Result<Option<Event>, String> {
        loop {
            if let Some(event) = self.take()? {
                return Ok(Some(event));
            }
            match self.response.chunk().await? {
                Some(bytes) => {
                    if self.buffer.len() - self.start + bytes.len() > MAX_LINE {
                        self.spoiled = true;
                        return Err("an MCP event exceeds 32 MiB".into());
                    }
                    if self.start > 0 && self.start * 2 >= self.buffer.len() {
                        self.buffer.drain(..self.start);
                        self.start = 0;
                    }
                    self.buffer.extend_from_slice(&bytes);
                }
                None => return Ok(None),
            }
        }
    }

    /// The next event the lines read so far finish.
    fn take(&mut self) -> Result<Option<Event>, String> {
        loop {
            let rest = &self.buffer[self.start..];
            let Some(end) = rest.iter().position(|byte| *byte == b'\n' || *byte == b'\r') else { return Ok(None) };
            // A carriage return at the end may yet be followed by its line feed.
            if rest[end] == b'\r' && end + 1 == rest.len() {
                return Ok(None);
            }
            let skip = if rest[end] == b'\r' && rest.get(end + 1) == Some(&b'\n') { 2 } else { 1 };
            let Ok(line) = String::from_utf8(rest[..end].to_vec()) else {
                self.spoiled = true;
                return Err("an MCP event is not UTF-8".into());
            };
            self.start += end + skip;
            if line.is_empty() {
                let kind = std::mem::take(&mut self.kind);
                let data = std::mem::take(&mut self.data).join("\n");
                // The id stands for an event that dispatches nothing too, as
                // the one a server primes a stream with.
                let id = self.id.clone();
                if id.is_some() {
                    self.last_id.clone_from(&id);
                }
                if data.is_empty() {
                    continue;
                }
                return Ok(Some(Event { kind: if kind.is_empty() { "message".into() } else { kind }, data, id }));
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line.as_str(), ""),
            };
            match field {
                "event" => self.kind = value.to_string(),
                "data" => self.data.push(value.to_string()),
                "id" if !value.contains('\0') => self.id = Some(value.to_string()),
                "retry" => self.retry = value.parse().ok().or(self.retry),
                _ => {}
            }
        }
    }
}
