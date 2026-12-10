//! Files named in the words: `@` and the start of a name lists the files
//! of the conversation's project that answer it, searched on the machine
//! it lives on; the one chosen is written into the words as its path.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::file_search::{FileMatch, FileSearchRequest, FileSearchResult, FileSearchScope};
use ratatui::text::{Line, Span};

use super::TalkPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::quiet;
use crate::paint::Row;
use crate::view::Ask;

/// The most files listed at once.
const LISTED: usize = 8;

#[derive(Default)]
pub(super) struct Mention {
    /// The search its machine keeps for this page, once it began.
    search: Option<String>,
    opening: bool,
    /// The name last asked for.
    asked: Option<String>,
    /// What answered a name: the name, whether the search had finished,
    /// how many answer it in all, and the first of them.
    found: Option<(String, bool, usize, Vec<FileMatch>)>,
    /// The search could not begin, and why.
    failed: Option<String>,
    at: usize,
    /// The words the list was closed over with Esc.
    left: Option<String>,
}

/// What came back for the files.
pub(super) enum Came {
    Opened(Result<String, String>),
    Found(Result<(String, bool, usize, Vec<FileMatch>), String>),
}

impl TalkPage {
    /// The name begun after `@` just before the caret, and where the `@`
    /// stands: at the start of the words or after a space.
    fn mentioned(&self) -> Option<(usize, &str)> {
        let head = self.editor.head();
        let at = head.rfind('@')?;
        let name = &head[at + 1..];
        let begins = head[..at].chars().next_back().is_none_or(char::is_whitespace);
        (begins && !name.contains(char::is_whitespace)).then_some((at, name))
    }

    /// Whether the list of files is open.
    pub(super) fn mention_open(&self) -> bool {
        self.cursor.is_none()
            && self.gone.is_none()
            && self.editing.is_none()
            && self.mentioned().is_some()
            && self.mention.left.as_deref() != Some(self.editor.head())
    }

    /// The words changed: where a name is begun, its files are asked for.
    pub(super) fn mention_typed(&mut self) -> Option<Ask> {
        let (_, name) = self.mentioned()?;
        let name = name.to_string();
        let (resident, machine) = self.target();
        match &self.mention.search {
            None if self.mention.opening || self.mention.failed.is_some() => None,
            None => {
                self.mention.opening = true;
                let scope = FileSearchScope::Resident { resident, roots: Vec::new() };
                Some(Ask::new(move |world| async move {
                    Came::Opened(match world.find_files(Some(machine), FileSearchRequest::Open { scope }).await {
                        Ok(reply) => match reply.result {
                            FileSearchResult::Started { search } => Ok(search),
                            other => Err(format!("{other:?}")),
                        },
                        Err(error) => Err(error.to_string()),
                    })
                }))
            }
            Some(_) if self.mention.asked.as_deref() == Some(name.as_str()) => None,
            Some(search) => {
                self.mention.asked = Some(name.clone());
                let search = search.clone();
                Some(Ask::new(move |world| async move {
                    let request = FileSearchRequest::Query { search, query: name, limit: LISTED };
                    Came::Found(match world.find_files(Some(machine), request).await {
                        Ok(reply) => match reply.result {
                            FileSearchResult::Matches { query, ready, total, files } => {
                                Ok((query, ready, total, files))
                            }
                            other => Err(format!("{other:?}")),
                        },
                        Err(error) => Err(error.to_string()),
                    })
                }))
            }
        }
    }

    pub(super) fn mention_came(&mut self, came: Came) -> Act {
        match came {
            Came::Opened(Ok(search)) => {
                self.mention.opening = false;
                self.mention.search = Some(search);
            }
            Came::Opened(Err(why)) => {
                self.mention.opening = false;
                self.mention.failed = Some(why);
            }
            Came::Found(Ok(found)) => {
                // An answer to a name since changed is passed over.
                if self.mentioned().is_some_and(|(_, name)| name == found.0) {
                    let scanning = !found.1;
                    self.mention.found = Some(found);
                    self.mention.at = 0;
                    // A search still reading the files is asked again.
                    if scanning {
                        self.mention.asked = None;
                    }
                }
            }
            Came::Found(Err(why)) => self.mention.failed = Some(why),
        }
        // A name typed while the search began, or one still being read.
        self.mention_typed().map_or(Act::Stay, Act::Ask)
    }

    /// The files that answer the name begun.
    fn mention_files(&self) -> &[FileMatch] {
        match (&self.mention.found, self.mentioned()) {
            (Some((name, _, _, files)), Some((_, begun))) if name == begun => files,
            _ => &[],
        }
    }

    /// A key while the list is open; none where the key is for the words.
    pub(super) fn mention_key(&mut self, key: &KeyEvent) -> Option<Act> {
        let count = self.mention_files().len();
        let last = count.saturating_sub(1);
        self.mention.at = self.mention.at.min(last);
        match key.code {
            KeyCode::Esc => self.mention.left = Some(self.editor.head().to_string()),
            KeyCode::Up if count > 0 => self.mention.at = self.mention.at.saturating_sub(1),
            KeyCode::Down if count > 0 => self.mention.at = (self.mention.at + 1).min(last),
            KeyCode::Tab | KeyCode::Enter if count > 0 => {
                let path = self.mention_files()[self.mention.at].path.clone();
                let (at, _) = self.mentioned()?;
                // The path stands where the name was begun, as words.
                self.editor.replace_head(at, &format!("{path} "));
                self.mention.found = None;
                self.mention.asked = None;
                self.typed();
            }
            _ => return None,
        }
        Some(Act::Stay)
    }

    /// The list as rows over the place to type, and which is chosen.
    pub(super) fn mention_rows(&self, ctx: &Ctx) -> (Vec<Row>, Option<usize>) {
        let look = &ctx.look;
        let words = &ctx.words;
        let files = self.mention_files();
        if files.is_empty() {
            let said = match (&self.mention.failed, &self.mention.found, self.mentioned()) {
                (Some(_), ..) => words.mention_unsearched(),
                (None, Some((name, true, ..)), Some((_, begun))) if name == begun && !begun.is_empty() => {
                    words.mention_none()
                }
                (None, _, Some((_, ""))) => words.mention_hint(),
                _ => words.mention_searching(),
            };
            return (vec![Row::new(quiet(ctx, said))], None);
        }
        let rows = files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                Row::new(Line::from(Span::styled(file.relative.clone(), look.text(Role::Text))))
                    .right(Line::from(Span::styled(file.root.clone(), look.text(Role::Faint))))
                    .item(index)
            })
            .collect();
        (rows, Some(self.mention.at.min(files.len() - 1)))
    }

    /// Lets the search go as the page is left.
    pub(super) fn mention_close(&mut self) -> Option<Ask> {
        let search = self.mention.search.take()?;
        let (_, machine) = self.target();
        Some(Ask::new(move |world| async move {
            let _ = world.find_files(Some(machine), FileSearchRequest::Close { search }).await;
        }))
    }
}
