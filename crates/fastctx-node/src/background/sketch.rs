//! Read literal film marks, never an executable program. Repeats count
//! the original once, and cannot refer to earlier repeats.

use fastctx_types::background::film::{Brush, Color, MAX_MARKS, Mark, valid_strokes};
use serde::Deserialize;

type Error = &'static str;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawing {
    drawing: String,
}

pub(super) fn decode(reply: &str) -> Result<Vec<Mark>, Error> {
    let drawing = serde_json::from_str::<Drawing>(reply).map_err(|_| "Use one JSON drawing string.")?.drawing;
    if drawing.len() > 6000 {
        return Err("Use a shorter drawing.");
    }
    let mut marks = Vec::new();
    let mut available = 0;
    for (index, statement) in drawing.trim().trim_end_matches(';').split(';').enumerate() {
        if index >= 40 {
            return Err("Use at most 40 calls.");
        }
        let (name, args) = statement
            .trim()
            .strip_prefix("r.")
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once('('))
            .ok_or("Separate literal r.method(...) calls with semicolons.")?;
        let mut args = args.split(',').map(str::trim);
        if name == "repeat" {
            repeat(&mut marks, available, &numbers(args)?)?;
            available = 0;
        } else {
            let brush = serde_json::from_value(serde_json::Value::String(name.trim().to_owned()))
                .map_err(|_| "Use only the listed film brushes.")?;
            let color = color(args.next().unwrap_or_default())?;
            let mark = Mark { brush, color, args: numbers(args)? };
            if !mark.valid() {
                return Err("Check each brush signature and fit the marks inside 244 by 170.");
            }
            marks.push(mark);
            available += 1;
        }
        if marks.len() > MAX_MARKS {
            return Err("Reduce the number of repeated marks.");
        }
    }
    if !valid_strokes(&marks) {
        return Err("Simplify the drawing and use fewer points.");
    }
    Ok(marks)
}

fn quoted(name: &str) -> Option<&str> {
    let literal = |quote| name.strip_prefix(quote).and_then(|s| s.strip_suffix(quote));
    literal('\'').or_else(|| literal('"'))
}

fn color(name: &str) -> Result<Color, Error> {
    let name = quoted(name).ok_or("Quote each palette name.")?;
    match name {
        "red" => Ok(Color::Clay),
        "charcoal" => Ok(Color::Ink),
        "peach" => Ok(Color::Apricot),
        _ => serde_json::from_value(serde_json::Value::String(name.to_string()))
            .map_err(|_| "Use only colors from the film palette."),
    }
}

fn numbers<'a>(args: impl Iterator<Item = &'a str>) -> Result<Vec<i16>, Error> {
    args.take(49)
        .map(|a| quoted(a).unwrap_or(a).parse::<i16>().map_err(|_| "Use integer coordinates without expressions."))
        .collect()
}

fn repeat(marks: &mut Vec<Mark>, available: usize, args: &[i16]) -> Result<(), Error> {
    let message = "Repeat a group of preceding simple marks, with a total of 2 to 8 including the original.";
    let &[last, total, dx, dy] = args else { return Err(message) };
    if last <= 0
        || last as usize > available
        || !(2..=8).contains(&total)
        || (dx == 0 && dy == 0)
        || !(-244..=244).contains(&dx)
        || !(-170..=170).contains(&dy)
        || marks.len() + last as usize * (total as usize - 1) > MAX_MARKS
    {
        return Err(message);
    }
    let end = marks.len();
    for n in 1..total {
        for index in end - last as usize..end {
            let mut mark = marks[index].clone();
            let points = match mark.brush {
                Brush::Box | Brush::Oval | Brush::Dot | Brush::Bars | Brush::Rays => &mut mark.args[..2],
                _ => &mut mark.args[..],
            };
            for xy in points.chunks_exact_mut(2) {
                xy[0] += n * dx;
                xy[1] += n * dy;
            }
            if !mark.valid() {
                return Err("The repeated marks extend outside the canvas.");
            }
            marks.push(mark);
        }
    }
    Ok(())
}
