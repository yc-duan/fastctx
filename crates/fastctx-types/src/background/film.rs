//! Static plan artwork. Only flat, bounded marks from a fixed palette
//! cross the wire. A repeat is expanded by the author before publication.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Illustration {
    pub scene: String,
    /// The text is readable while a drawing is still pending.
    pub strokes: Option<Vec<Mark>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub brush: Brush,
    pub color: Color,
    pub args: Vec<i16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    Box,
    Oval,
    Poly,
    Blob,
    Line,
    Flow,
    Dash,
    Arrow,
    Route,
    Dot,
    Rays,
    Bars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Paper,
    Ash,
    Apricot,
    Ink,
    Clay,
    Mist,
    Tint,
    Soft,
    Bold,
    Fine,
}

pub const MAX_MARKS: usize = 80;

impl Illustration {
    pub fn validate(&self) -> bool {
        super::brief::line(&self.scene, 160) && self.strokes.as_ref().is_none_or(|strokes| valid_strokes(strokes))
    }
}

pub fn valid_strokes(strokes: &[Mark]) -> bool {
    (1..=MAX_MARKS).contains(&strokes.len())
        && strokes.iter().all(Mark::valid)
        && strokes.iter().map(Mark::weight).sum::<usize>() <= 340
}

impl Mark {
    // Include each spoke and bar in the cost of a drawing.
    fn weight(&self) -> usize {
        match self.brush {
            Brush::Rays => self.args[4] as usize,
            Brush::Bars => self.args.len() - 3,
            Brush::Arrow | Brush::Route => 4,
            _ => self.args.len().div_ceil(2),
        }
    }

    pub fn valid(&self) -> bool {
        use Brush::*;
        let a = &self.args;
        if !(3..=48).contains(&a.len()) || a.iter().any(|v| !(-24..=268).contains(v)) {
            return false;
        }
        let (x, y) = (a[0], a[1]);
        let on_page = |x: i16, y: i16| (-12..=256).contains(&x) && (-12..=182).contains(&y);
        if !on_page(x, y) {
            return false;
        }
        match self.brush {
            Box => a.len() == 5 && a[2] > 0 && a[3] > 0 && a[4] >= 0 && on_page(x + a[2], y + a[3]),
            Oval => a.len() == 4 && a[2] > 0 && a[3] > 0 && on_page(x - a[2], y - a[3]) && on_page(x + a[2], y + a[3]),
            Dot => a.len() == 3 && (1..=8).contains(&a[2]),
            Rays => a.len() == 5 && a[2] >= 0 && a[3] > a[2] && a[3] <= 110 && (3..=16).contains(&a[4]),
            Bars => {
                (4..=27).contains(&a.len())
                    && a[2] > 0
                    && on_page(x + (a.len() as i16 - 4) * a[2], y)
                    && a[3..].iter().all(|h| *h >= 0 && on_page(x, y - h) && on_page(x, y + h))
            }
            Arrow | Route => a.len() == 4 && on_page(a[2], a[3]) && (x, y) != (a[2], a[3]),
            Poly | Blob | Line | Flow | Dash => {
                let closed = matches!(self.brush, Poly | Blob);
                a.len().is_multiple_of(2)
                    && a.len() >= if closed { 6 } else { 4 }
                    && a.chunks_exact(2).all(|p| on_page(p[0], p[1]))
                    && a.chunks_exact(2).any(|p| (x, y) != (p[0], p[1]))
            }
        }
    }
}
