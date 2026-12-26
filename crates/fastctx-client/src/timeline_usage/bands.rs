//! Re-bin the visible range without folding a long session on every
//! refresh. Full blocks are shared by all zoom levels. Partial edges and
//! the newest block are read directly, so exact request totals survive.

use super::meters::Point;
use fastctx_types::timeline_usage::{Band, Report, Tokens};

const WIDTH: usize = 200;
const BLOCK: usize = 32;

#[derive(Clone, Copy, Default)]
struct Span {
    tokens: Tokens,
    input: Option<[u64; 2]>,
    hit: Option<[u16; 2]>,
    aggregate: u32,
}

fn merge<T: Ord + Copy>(range: &mut Option<[T; 2]>, other: Option<[T; 2]>) {
    if let Some([a, b]) = other {
        *range = Some(range.map_or([a, b], |[lo, hi]| [lo.min(a), hi.max(b)]));
    }
}

impl Span {
    fn add(&mut self, part: Span) {
        self.tokens.add(part.tokens);
        self.aggregate += part.aggregate;
        merge(&mut self.input, part.input);
        merge(&mut self.hit, part.hit);
    }

    fn measure(point: Point) -> Self {
        let tokens = point.tokens;
        let n = tokens.input();
        let hit = (n != 0).then(|| {
            let input = u128::from(n);
            let value = ((u128::from(tokens.read) * 10_000 + input / 2) / input) as u16;
            [value, value]
        });
        Self { tokens, input: Some([n, n]), hit, aggregate: u32::from(point.aggregate) }
    }

    fn sum(points: &[Point]) -> Self {
        let mut span = Self::default();
        for point in points {
            span.add(Self::measure(*point));
        }
        span
    }
}

pub(super) struct Trace {
    pub points: Vec<Point>,
    blocks: Vec<Span>,
}

impl Trace {
    pub fn new(points: Vec<Point>) -> Self {
        let blocks = points.chunks_exact(BLOCK).map(Span::sum).collect();
        Self { points, blocks }
    }

    pub fn push(&mut self, point: Point) {
        self.points.push(point);
        let end = self.points.len();
        if end.is_multiple_of(BLOCK) {
            self.blocks.push(Span::sum(&self.points[end - BLOCK..]));
        }
    }

    pub fn extra(&self) -> usize {
        self.blocks.capacity() * size_of::<Span>()
    }

    fn span(&self, mut from: usize, end: usize) -> Span {
        if end - from < BLOCK {
            return Span::sum(&self.points[from..end]);
        }
        let first = from.next_multiple_of(BLOCK);
        let mut span = Span::sum(&self.points[from..first]);
        from = first;
        while from + BLOCK <= end {
            span.add(self.blocks[from / BLOCK]);
            from += BLOCK;
        }
        span.add(Span::sum(&self.points[from..end]));
        span
    }

    pub fn draw(&self, start: usize, end: usize, compact: &[i64], report: &mut Report) {
        let total = self.points.len();
        if start != 0 || end != total {
            let n = total.min(WIDTH);
            report.overview = (0..n)
                .map(|i| {
                    let lo = i * total / n;
                    let hi = (i + 1) * total / n;
                    let span = self.span(lo, hi);
                    (span.tokens.input() / (hi - lo) as u64, span.hit.map(|v| v[0]))
                })
                .collect();
        }
        let count = (end - start).min(WIDTH);
        let mut marked = 0;
        for i in 0..count {
            let lo = start + i * (end - start) / count;
            let hi = start + (i + 1) * (end - start) / count;
            let span = self.span(lo, hi);
            let at = [self.points[lo].at, self.points[hi - 1].at];
            let until = if i + 1 == count { compact.len() } else { compact.partition_point(|&t| t <= at[1]) };
            report.bands.push(Band {
                range: [lo as u32, hi as u32],
                at,
                tokens: span.tokens,
                input: span.input.unwrap_or_default(),
                hit: span.hit,
                compactions: (until - marked) as u32,
            });
            report.aggregate += span.aggregate;
            report.tokens.add(span.tokens);
            marked = until;
        }
    }
}
