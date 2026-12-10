//! A picture drawn in the terminal: a file on some machine, a file the user
//! sent, or a picture a tool gave back. Each cell shows two of its pixels,
//! the upper in the cell's ink and the lower in its ground (`▀`): the whole
//! picture, if coarsely. Saving it, or opening it with this computer's
//! program, gives every pixel. Several together are gone through with `[`
//! and `]`.

use std::sync::Arc;

use base64::Engine as _;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::thumbnail::{Thumbnail, ThumbnailRequest};
use image::RgbaImage;
use image::imageops::FilterType;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};

use super::keep::{Held, Keeping, Kept, Thing};
use crate::app::{Act, Ctx};
use crate::design::{Depth, Look, Role, nearest_256, token};
use crate::pages::{quiet, wrong};
use crate::paint;
use crate::text;
use crate::view::{Ask, Got, View};

/// The longest side asked of a picture: far more than a terminal draws, and
/// what the graphical viewer asks.
const MOST: u32 = 1600;

struct Decoded {
    image: RgbaImage,
}

/// The picture `at` as read, or why it could not be.
struct Came(usize, Result<Arc<Decoded>, String>);

pub struct PicturePage {
    /// The way to the page, without the picture's own name.
    crumbs: Vec<String>,
    pictures: Vec<Thing>,
    at: usize,
    read: Vec<Option<Result<Arc<Decoded>, String>>>,
    /// The picture as last fitted to the screen: which, and its size then.
    fitted: Option<(usize, u32, u32, RgbaImage)>,
    keeping: Keeping,
}

fn unpack(thumbnail: Thumbnail) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD.decode(thumbnail.base64).map_err(|error| error.to_string())
}

/// Reads the picture `at` small enough to draw, and decodes it.
fn fetch(at: usize, thing: Thing) -> Ask {
    Ask::new(move |world| async move {
        let bytes = match &thing.held {
            Held::File { machine, path } => {
                let asked = ThumbnailRequest { path: path.clone(), max: MOST };
                world.thumbnail(Some(machine.clone()), asked).await.map_err(|error| error.to_string()).and_then(unpack)
            }
            Held::Attachment(source) => world
                .thumbnail_attachment(source.clone(), MOST)
                .await
                .map_err(|error| error.to_string())
                .and_then(unpack),
            Held::Bytes(bytes) => Ok(bytes.to_vec()),
        };
        let decoded = match bytes {
            Ok(bytes) => tokio::task::spawn_blocking(move || {
                let image = image::load_from_memory(&bytes).map_err(|error| error.to_string())?;
                Ok(Arc::new(Decoded { image: image.to_rgba8() }))
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|decoded| decoded),
            Err(why) => Err(why),
        };
        Came(at, decoded)
    })
}

impl PicturePage {
    pub fn new(crumbs: Vec<String>, pictures: Vec<Thing>, at: usize) -> Self {
        let read = pictures.iter().map(|_| None).collect();
        Self {
            crumbs,
            at: at.min(pictures.len().saturating_sub(1)),
            pictures,
            read,
            fitted: None,
            keeping: Keeping::default(),
        }
    }

    /// Reads the picture shown, where it is not read yet.
    fn reading(&self) -> Vec<Ask> {
        match (self.read.get(self.at), self.pictures.get(self.at)) {
            (Some(None), Some(thing)) => vec![fetch(self.at, thing.clone())],
            _ => Vec::new(),
        }
    }

    /// The picture shown, fitted to `cells` wide and `rows` high: two pixels
    /// to a cell, never larger than it is.
    fn fit(&mut self, cells: u16, rows: u16) -> Option<&RgbaImage> {
        let Some(Some(Ok(decoded))) = self.read.get(self.at) else { return None };
        let (width, height) = decoded.image.dimensions();
        let scale = (f64::from(cells) / f64::from(width)).min(f64::from(rows) * 2.0 / f64::from(height)).min(1.0);
        let fitted_width = ((f64::from(width) * scale).round() as u32).max(1);
        let fitted_height = ((f64::from(height) * scale).round() as u32).max(1);
        let stale = self
            .fitted
            .as_ref()
            .is_none_or(|(at, width, height, _)| *at != self.at || *width != fitted_width || *height != fitted_height);
        if stale {
            let image = image::imageops::resize(&decoded.image, fitted_width, fitted_height, FilterType::Triangle);
            self.fitted = Some((self.at, fitted_width, fitted_height, image));
        }
        self.fitted.as_ref().map(|(_, _, _, image)| image)
    }
}

/// The colour a pixel shows over the page's ground.
fn colour(look: &Look, pixel: Option<&image::Rgba<u8>>) -> Color {
    let ground = token(look.theme, Role::Ground);
    let (r, g, b) = match pixel {
        Some(image::Rgba([r, g, b, alpha])) => {
            let over = |value: u8, under: u8| {
                ((u16::from(value) * u16::from(*alpha) + u16::from(under) * (255 - u16::from(*alpha))) / 255) as u8
            };
            (over(*r, ground.0), over(*g, ground.1), over(*b, ground.2))
        }
        None => ground,
    };
    match look.depth {
        Depth::Ansi256 => Color::Indexed(nearest_256((r, g, b))),
        _ => Color::Rgb(r, g, b),
    }
}

/// Lays `image` in the middle of `area`, two of its pixels to a cell.
fn lay(buffer: &mut Buffer, area: Rect, image: &RgbaImage, look: &Look) {
    let (width, height) = image.dimensions();
    let rows = height.div_ceil(2) as u16;
    let left = area.x + area.width.saturating_sub(width as u16) / 2;
    let top = area.y + area.height.saturating_sub(rows) / 2;
    for row in 0..rows.min(area.height) {
        for column in 0..(width as u16).min(area.width) {
            let upper = image.get_pixel_checked(u32::from(column), u32::from(row) * 2);
            let lower = image.get_pixel_checked(u32::from(column), u32::from(row) * 2 + 1);
            let cell = &mut buffer[(left + column, top + row)];
            cell.set_symbol("▀");
            cell.set_fg(colour(look, upper));
            cell.set_bg(colour(look, lower));
        }
    }
}

impl View for PicturePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.reading()
    }

    fn typing(&self) -> bool {
        self.keeping.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        self.keeping.paste(&text);
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        match got.downcast::<Came>() {
            Ok(came) => {
                let Came(at, read) = *came;
                if let Some(slot) = self.read.get_mut(at) {
                    *slot = Some(read);
                }
            }
            Err(got) => {
                if let Ok(kept) = got.downcast::<Kept>() {
                    self.keeping.got(ctx, *kept);
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Some(act) = self.keeping.key(ctx, &key, self.pictures.get(self.at)) {
            return act;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char('[') | KeyCode::Left | KeyCode::Char(']') | KeyCode::Right => {
                let forward = matches!(key.code, KeyCode::Char(']') | KeyCode::Right);
                let next = if forward {
                    (self.at + 1).min(self.pictures.len().saturating_sub(1))
                } else {
                    self.at.saturating_sub(1)
                };
                if next != self.at {
                    self.at = next;
                    self.keeping.said = None;
                    return Act::All(self.reading().into_iter().map(Act::Ask).collect());
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let buffer = frame.buffer_mut();
        let Some(thing) = self.pictures.get(self.at).cloned() else { return };
        let mut crumbs = self.crumbs.clone();
        crumbs.push(thing.name.clone());
        // Its name says its kind; what it is read as here may be another.
        let mut said: Vec<String> = Vec::new();
        if let Some(Some(Ok(decoded))) = self.read.get(self.at) {
            let (width, height) = decoded.image.dimensions();
            said.push(words.file_pixels(width, height));
        }
        if self.pictures.len() > 1 {
            said.push(words.file_of(self.at + 1, self.pictures.len()));
        }
        let right = Line::from(Span::styled(said.join("  ·  "), look.text(Role::Muted)));
        paint::header(buffer, parts.header, look, &crumbs, &right);
        // The picture takes the whole width of the screen, its edges aside.
        let room = Rect { x: area.x + 2, width: area.width.saturating_sub(4), ..parts.body };
        let note = match self.read.get(self.at) {
            Some(Some(Ok(_))) if matches!(look.depth, Depth::Ansi16 | Depth::Mono) => {
                Some(quiet(ctx, words.file_no_colour()))
            }
            Some(Some(Ok(_))) => {
                if let Some(image) = self.fit(room.width, room.height) {
                    lay(frame.buffer_mut(), room, image, look);
                }
                None
            }
            Some(Some(Err(why))) => Some(wrong(ctx, format!("{}: {}", words.file_failed(), text::first_line(why)))),
            _ => Some(quiet(ctx, words.file_reading())),
        };
        let buffer = frame.buffer_mut();
        if let Some(note) = note {
            paint::line(buffer, parts.body.x, parts.body.y, parts.body.width, &note, &Line::default(), false, look);
        }
        let said = self
            .keeping
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        if let Some(said) = said {
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &said, &Line::default(), false, look);
        }
        let mut keys = self.keeping.keys(ctx);
        if self.pictures.len() > 1 {
            keys.push(("[ ]", words.file_key_other()));
        }
        keys.push(("Esc", words.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
        self.keeping.draw(ctx, frame, area);
    }
}
