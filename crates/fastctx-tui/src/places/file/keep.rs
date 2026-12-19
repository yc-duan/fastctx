//! Bringing a file to this computer: saved where the user names, or kept a
//! while to be opened with this computer's own program. What is brought is
//! a file on some machine, a file the user sent or a picture a host kept,
//! or bytes that came with the conversation itself.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_client::file_read::Read;
use fastctx_types::access::Written;
use fastctx_types::attachments::AttachmentSource;
use fastctx_types::file_read::{FileRange, ReadFileRequest};
use ratatui::Frame;
use ratatui::layout::Rect;
use tokio::io::{AsyncSeekExt as _, AsyncWriteExt as _};

use crate::app::{Act, Ctx};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::outside;
use crate::view::Ask;

/// Where a file's bytes are had from.
#[derive(Clone, Debug)]
pub enum Held {
    File { machine: Written, path: String },
    Attachment(AttachmentSource),
    Bytes(Arc<Vec<u8>>),
}

/// Something to be brought here: where it is had from, and what it is.
#[derive(Clone, Debug)]
pub struct Thing {
    pub held: Held,
    pub name: String,
    pub mime: Option<String>,
    pub size: Option<u64>,
}

impl Thing {
    pub fn file(machine: Written, path: String) -> Self {
        let name = super::leaf(&path).to_string();
        Self { held: Held::File { machine, path }, name, mime: None, size: None }
    }

    /// Where it is, as people read it.
    pub fn place(&self) -> Option<String> {
        match &self.held {
            Held::File { machine, path } => Some(format!("{machine}:{path}")),
            _ => None,
        }
    }

    /// Whether it is a picture the terminal can draw.
    pub fn is_picture(&self) -> bool {
        match &self.mime {
            Some(mime) => ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&mime.as_str()),
            None => matches!(super::kind(&self.name), super::Kind::Picture),
        }
    }
}

/// Why a file was not saved.
pub enum Unkept {
    /// A file of that name is there already.
    Exists,
    Failed(String),
}

/// What became of keeping or opening a file.
pub enum Kept {
    Saved(Result<PathBuf, Unkept>),
    Opened(Result<(), String>),
}

/// Writes what `held` is into `to`, a file of its own: never over a file
/// that is there.
pub async fn save(world: &World, held: &Held, to: &Path) -> Result<PathBuf, Unkept> {
    let failed = |error: std::io::Error| Unkept::Failed(error.to_string());
    if tokio::fs::try_exists(to).await.map_err(failed)? {
        return Err(Unkept::Exists);
    }
    if let Held::Attachment(AttachmentSource::Upload(receipt)) = held {
        return match fastctx_client::storage::save_as(world, receipt.clone(), to).await {
            Ok(()) => Ok(to.to_owned()),
            Err(fastctx_client::Error::Io(why)) if why.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(Unkept::Exists)
            }
            Err(why) => Err(Unkept::Failed(why.to_string())),
        };
    }
    let name = to.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    let part = to.with_file_name(format!(".{name}.part"));
    let mut file = tokio::fs::File::create(&part).await.map_err(failed)?;
    let written = write(world, held, &mut file).await;
    drop(file);
    if let Err(why) = written {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(Unkept::Failed(why));
    }
    // A file that came under the name meanwhile is not written over.
    if tokio::fs::try_exists(to).await.map_err(failed)? {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(Unkept::Exists);
    }
    tokio::fs::rename(&part, to).await.map_err(failed)?;
    Ok(to.to_path_buf())
}

/// Brings `held` here as `name` and hands it to this computer's program
/// for its kind.
pub async fn open(world: &World, held: &Held, name: &str) -> Result<(), String> {
    let folder = std::env::temp_dir().join("fastctx-opened").join(format!(
        "{}-{}",
        std::process::id(),
        jiff::Timestamp::now().as_millisecond()
    ));
    tokio::fs::create_dir_all(&folder).await.map_err(|error| error.to_string())?;
    let path = folder.join(safe(name));
    let mut file = tokio::fs::File::create(&path).await.map_err(|error| error.to_string())?;
    write(world, held, &mut file).await?;
    drop(file);
    outside::open_file(&path)
}

/// Writes the bytes of `held` into `file`, from its start.
async fn write(world: &World, held: &Held, file: &mut tokio::fs::File) -> Result<u64, String> {
    let mut reading = match held {
        Held::Bytes(bytes) => {
            file.write_all(bytes).await.map_err(|error| error.to_string())?;
            file.flush().await.map_err(|error| error.to_string())?;
            return Ok(bytes.len() as u64);
        }
        Held::File { machine, path } => {
            world.read_file(Some(machine.clone()), ReadFileRequest { path: path.clone(), range: FileRange::All })
        }
        Held::Attachment(source) => world.read_attachment(source.clone()),
    };
    let mut written = 0u64;
    while let Some(read) = reading.next().await.map_err(|error| error.to_string())? {
        match read {
            // A read that starts over hands out the file from its start.
            Read::Opened(_) => {
                file.set_len(0).await.map_err(|error| error.to_string())?;
                file.seek(SeekFrom::Start(0)).await.map_err(|error| error.to_string())?;
                written = 0;
            }
            Read::Bytes(bytes) => {
                file.write_all(&bytes).await.map_err(|error| error.to_string())?;
                written += bytes.len() as u64;
            }
        }
    }
    file.flush().await.map_err(|error| error.to_string())?;
    Ok(written)
}

/// `name` as a file's name on this computer: no folders, nothing a system
/// takes for something else.
fn safe(name: &str) -> String {
    let named: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
    let named = named.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if named.is_empty() { "file".to_string() } else { named }
}

/// Whether a file named `name` is a program, or a script a system runs when
/// it is opened, rather than shows.
pub fn runs(name: &str) -> bool {
    const RUN: &[&str] = &[
        "exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "pif", "cpl", "msc", "ps1", "psm1", "vbs", "vbe",
        "js", "jse", "wsf", "wsh", "hta", "lnk", "url", "reg", "jar", "sh", "bash", "zsh", "fish", "command", "app",
        "pkg", "dmg", "run", "bin", "appimage", "deb", "rpm", "apk", "py", "pyw", "pl", "rb", "desktop",
    ];
    let leaf = super::leaf(name);
    let ending = leaf.rsplit_once('.').map(|(_, ending)| ending.to_lowercase()).unwrap_or_default();
    RUN.contains(&ending.as_str())
}

/// Where a file is saved unless the user names another place: the folder
/// for downloads where there is one, else the home folder.
fn default_place(name: &str) -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let folder = match home {
        Some(home) if home.join("Downloads").is_dir() => home.join("Downloads"),
        Some(home) => home,
        None => PathBuf::from("."),
    };
    folder.join(safe(name))
}

/// Saving and opening, as a page that shows a file offers them: `s` asks
/// where to save it, `o` opens it with this computer's program.
#[derive(Default)]
pub struct Keeping {
    form: Option<Form>,
    /// What came of the last, said under the page.
    pub said: Option<(String, bool)>,
}

impl Keeping {
    pub fn typing(&self) -> bool {
        self.form.is_some()
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(form) = &mut self.form {
            form.paste(text);
        }
    }

    /// A key, where it is one of these; none where it is not.
    pub fn key(&mut self, ctx: &Ctx, key: &KeyEvent, thing: Option<&Thing>) -> Option<Act> {
        let words = &ctx.words;
        if let Some(form) = &mut self.form {
            match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.form = None,
                Formed::Send => {
                    let Some(thing) = thing else { return Some(Act::Stay) };
                    let to = PathBuf::from(form.text("path").trim());
                    if to.as_os_str().is_empty() {
                        return Some(Act::Stay);
                    }
                    form.working(ctx);
                    let held = thing.held.clone();
                    return Some(Act::Ask(Ask::new(move |world| async move {
                        Kept::Saved(save(&world, &held, &to).await)
                    })));
                }
            }
            return Some(Act::Stay);
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return None;
        }
        let thing = thing?;
        match key.code {
            KeyCode::Char('s') => {
                let place = default_place(&thing.name).display().to_string();
                let field = Field::text("path", words.file_save_to(), &place).needed();
                self.form = Some(Form::new(words.file_save_title(), words.file_save(), vec![field]));
                Some(Act::Stay)
            }
            KeyCode::Char('o') => {
                if outside::remote() {
                    self.said = Some((words.file_remote().to_string(), true));
                    return Some(Act::Stay);
                }
                if runs(&thing.name) {
                    self.said = Some((words.file_program().to_string(), true));
                    return Some(Act::Stay);
                }
                self.said = Some((words.file_opening().to_string(), false));
                let (held, name) = (thing.held.clone(), thing.name.clone());
                Some(Act::Ask(Ask::new(move |world| async move { Kept::Opened(open(&world, &held, &name).await) })))
            }
            _ => None,
        }
    }

    pub fn got(&mut self, ctx: &Ctx, kept: Kept) {
        let words = &ctx.words;
        match kept {
            Kept::Saved(Ok(path)) => {
                self.form = None;
                self.said = Some((words.file_saved(&path.display().to_string()), false));
            }
            Kept::Saved(Err(Unkept::Exists)) => match &mut self.form {
                Some(form) => form.wrong("path", words.file_exists()),
                None => self.said = Some((words.file_exists().to_string(), true)),
            },
            Kept::Saved(Err(Unkept::Failed(why))) => match &mut self.form {
                Some(form) => form.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
            Kept::Opened(Ok(())) => self.said = Some((words.file_opened().to_string(), false)),
            Kept::Opened(Err(why)) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
        }
    }

    /// The keys these are, for the page's foot.
    pub fn keys<'a>(&self, ctx: &'a Ctx) -> Vec<(&'a str, &'a str)> {
        let words = &ctx.words;
        let mut keys = vec![("s", words.file_save())];
        if !outside::remote() {
            keys.push(("o", words.file_key_open()));
        }
        keys
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        if let Some(form) = &mut self.form {
            form.draw_panel(ctx, frame, area, None);
        }
    }
}
