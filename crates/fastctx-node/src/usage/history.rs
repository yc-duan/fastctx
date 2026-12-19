//! Completed days are indexed once, and kept indexed beside the ledger
//! (`super::day_index`). Prefix sums retain exact moving-day and reset
//! boundaries.
use super::ledger::{self, Entry, Reading, Use};
use super::tail::Tail;
use fastctx_types::access::HubAccount;
use fastctx_types::usage::{KindsUsd, Tokens, Usd};
use jiff::{SignedDuration, Timestamp};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The interval boundaries are shared by both the rolling-day cuts and
/// the finished report, including a manager's separately filtered view.
pub(super) struct Rows {
    pub entries: Vec<Entry>,
    pub spans: Vec<super::report::Span>,
    pub boundaries: Vec<Timestamp>,
    pub with_windows: bool,
}

pub(super) struct Cuts<'a> {
    pub extra: &'a [Timestamp],
    pub with_windows: bool,
}

#[derive(Default)]
pub(super) struct History {
    days: HashMap<PathBuf, Day>,
    /// Today's, read on as its file grows rather than again each report
    /// (`tail`): the day still being written.
    today: Option<(PathBuf, Tail, Day)>,
    /// Whether past days are read from their index beside the ledger, and
    /// indexed there when read from their files (`super::day_index`), as
    /// the book's holder says.
    pub lasting: bool,
    /// What this life of the book did with the index: pruned it of days that
    /// are gone; held a day read from it against its file; and found one
    /// that differed, after which it reads the files alone.
    pruned: bool,
    checked: bool,
    distrusted: bool,
}
/// A group of a day's use as its index keeps it: its key, whose use it is,
/// and the group's use through each of its points.
pub(super) type GroupParts = (String, Option<HubAccount>, Vec<(Timestamp, Use)>);

struct Group {
    who: Option<HubAccount>,
    /// Each point with the sum of the group's use through it, in time order.
    points: Vec<(Timestamp, Use)>,
}
#[derive(Default)]
pub(super) struct Day {
    readings: Vec<Entry>,
    /// By what is summed together; in this order the summaries are made.
    groups: BTreeMap<String, Group>,
    folded: Vec<Timestamp>,
}
impl Day {
    #[cfg(any(test, feature = "storage-drill"))]
    pub fn new(rows: &[Entry]) -> Self {
        let mut day = Self::default();
        day.extend(rows);
        day
    }

    fn read(file: &Path) -> io::Result<Self> {
        let mut day = Self::default();
        day.update(file, &mut Tail::default())?;
        Ok(day)
    }

    fn update(&mut self, file: &Path, tail: &mut Tail) -> io::Result<()> {
        let mut rows = Vec::new();
        tail.visit(file, |next| {
            if let Some((_, row)) = next {
                rows.push(row);
                if rows.len() >= 256 {
                    self.extend(&rows);
                    rows.clear();
                }
            } else {
                *self = Self::default();
            }
            Ok(())
        })?;
        self.extend(&rows);
        Ok(())
    }

    /// The day's readings and the logins' accounts, as written.
    pub(super) fn readings(&self) -> &[Entry] {
        &self.readings
    }

    /// When each summary the day holds was made.
    pub(super) fn folded(&self) -> &[Timestamp] {
        &self.folded
    }

    /// Each group of what was used, by its key: whose use it is, and the
    /// group's use through each of its points.
    pub(super) fn groups(&self) -> impl Iterator<Item = (&str, &Option<HubAccount>, &[(Timestamp, Use)])> {
        self.groups.iter().map(|(key, group)| (key.as_str(), &group.who, group.points.as_slice()))
    }

    /// The day of these parts, as `groups`, `readings` and `folded` tell them.
    pub(super) fn of_parts(readings: Vec<Entry>, groups: Vec<GroupParts>, folded: Vec<Timestamp>) -> Self {
        let groups = groups.into_iter().map(|(key, who, points)| (key, Group { who, points })).collect();
        Self { readings, groups, folded }
    }

    /// Adds rows written after those it holds: the day as `new` would make
    /// it of them all. A group's new points come after its old ones nearly
    /// always and are summed on from them; one that does not is taken back
    /// to each point's own use and summed again in order.
    fn extend<'a>(&mut self, rows: impl IntoIterator<Item = &'a Entry>) {
        // Each group grown, with how many points it held before.
        let mut grown: BTreeMap<String, usize> = BTreeMap::new();
        for row in rows {
            for (who, mut usage) in row.uses() {
                usage.call = None;
                let key = serde_json::to_string(&(
                    &who,
                    &usage.model,
                    usage.usd.is_some(),
                    usage.kinds.is_some(),
                    usage.fast,
                ))
                .expect("usage key serializes");
                let group = self.groups.entry(key.clone()).or_insert_with(|| Group { who, points: Vec::new() });
                grown.entry(key).or_insert(group.points.len());
                group.points.push((row.usage_at(), usage));
            }
            if matches!(row, Entry::Reading { .. } | Entry::Account { .. }) {
                self.readings.push(row.clone());
            }
            if matches!(row, Entry::Summary { .. }) {
                self.folded.push(row.at());
            }
        }
        for (key, held) in grown {
            let group = self.groups.get_mut(&key).expect("a group grown");
            let points = &mut group.points;
            let in_order = points[held..].windows(2).all(|pair| pair[0].0 <= pair[1].0)
                && (held == 0 || points[held - 1].0 <= points[held].0);
            if in_order {
                sum_from(points, held);
            } else {
                for index in (1..held).rev() {
                    let (before, after) = points.split_at_mut(index);
                    subtract(&mut after[0].1, &before[index - 1].1);
                }
                points.sort_by_key(|(at, _)| *at);
                sum_from(points, 0);
            }
        }
    }
    fn summaries(&self, cuts: &[Timestamp], periods: &[Timestamp], into: &mut Vec<Entry>) {
        for group in self.groups.values() {
            let Some((first, _)) = group.points.first() else { continue };
            let last = group.points.last().expect("nonempty").0;
            let hour = first.as_second().div_euclid(3600) * 3600;
            let end = last.as_second().div_euclid(3600) * 3600 + 3600;
            let mut edges: Vec<Timestamp> =
                (hour..=end).step_by(3600).map(|s| Timestamp::from_second(s).expect("existing day")).collect();
            let (from, to) = (edges[0], *edges.last().expect("an hour at least"));
            edges.extend(cuts.iter().copied().filter(|at| *at > from && *at < to));
            edges.extend(self.folded.iter().copied().filter(|at| at.as_second() >= hour && at.as_second() < end));
            for second in (hour..end).step_by(3600) {
                let end_of_hour = Timestamp::from_second(second + 3599).expect("existing hour");
                let cut = super::report::bucket(end_of_hour, periods);
                if cut.as_second() > second {
                    edges.push(cut);
                }
            }
            edges.sort();
            edges.dedup();
            for edge in edges.windows(2) {
                let low = group.points.partition_point(|(at, _)| *at < edge[0]);
                let high = group.points.partition_point(|(at, _)| *at < edge[1]);
                if low == high {
                    continue;
                }
                let mut usage = group.points[high - 1].1.clone();
                if low > 0 {
                    subtract(&mut usage, &group.points[low - 1].1);
                }
                into.push(Entry::Summary { at: edge[0], who: group.who.clone(), with: Vec::new(), usage });
            }
        }
    }
}

/// Sums each point of `points` from `from` on, on top of the sum through the
/// point before it: each point's own use becomes the group's through it.
fn sum_from(points: &mut [(Timestamp, Use)], from: usize) {
    let mut sum = match from {
        0 => Use { model: String::new(), fast: None, usd: None, tokens: Tokens::default(), kinds: None, call: None },
        _ => points[from - 1].1.clone(),
    };
    for (_, usage) in &mut points[from..] {
        sum.tokens.add(&usage.tokens);
        if let Some(usd) = usage.usd {
            sum.usd = Some(sum.usd.unwrap_or_default().saturating_add(usd));
        }
        if let Some(kinds) = usage.kinds {
            super::claude::add_kinds(sum.kinds.get_or_insert_with(Default::default), kinds);
        }
        usage.tokens = sum.tokens;
        usage.usd = sum.usd;
        usage.kinds = sum.kinds;
    }
}

fn subtract(to: &mut Use, from: &Use) {
    to.tokens.input -= from.tokens.input;
    to.tokens.cache_read -= from.tokens.cache_read;
    to.tokens.cache_write -= from.tokens.cache_write;
    to.tokens.output -= from.tokens.output;
    to.tokens.reasoning -= from.tokens.reasoning;
    if let Some(usd) = to.usd {
        to.usd = Some(usd.saturating_sub(from.usd.unwrap_or(Usd::ZERO)));
    }
    if let (Some(a), Some(b)) = (&mut to.kinds, from.kinds) {
        *a = KindsUsd {
            input: a.input.saturating_sub(b.input),
            cache_read: a.cache_read.saturating_sub(b.cache_read),
            cache_write: a.cache_write.saturating_sub(b.cache_write),
            output: a.output.saturating_sub(b.output),
        };
    }
}

impl History {
    pub fn invalidate(&mut self, file: &Path) {
        self.days.remove(file);
    }
    /// The ledger's rows since `since`: its readings as written, and what
    /// was used summed by the hour, each hour cut at the weeks' boundaries
    /// and at `cut`.
    pub fn entries(
        &mut self,
        path: &Path,
        since: Timestamp,
        now: Timestamp,
        reading: Option<&Reading>,
        resets: &[(Option<String>, fastctx_types::usage::UsageReset)],
        cut: &[Timestamp],
    ) -> io::Result<Vec<Entry>> {
        self.gather(path, since, now, reading, resets, Cuts { extra: cut, with_windows: true }).map(|rows| rows.entries)
    }

    pub fn gather(
        &mut self,
        path: &Path,
        since: Timestamp,
        now: Timestamp,
        reading: Option<&Reading>,
        resets: &[(Option<String>, fastctx_types::usage::UsageReset)],
        cut: Cuts<'_>,
    ) -> io::Result<Rows> {
        let files = ledger::days(path, since)?;
        let held: std::collections::HashSet<_> = files.iter().collect();
        self.days.retain(|file, _| held.contains(file));
        let lasting = self.lasting && !self.distrusted;
        if lasting && !self.pruned {
            super::day_index::prune(path, &files);
            self.pruned = true;
        }
        let today = ledger::day_file(path, now);
        let mut current = None;
        // Days read from the index wait here until one of them was held
        // against its file in this life of the book.
        let mut indexed = Vec::new();
        for file in &files {
            if *file == today {
                if self.today.as_ref().is_none_or(|(kept, _, _)| *kept != today) {
                    self.today = Some((today.clone(), Tail::default(), Day::default()));
                }
                let (_, tail, day) = self.today.as_mut().expect("today's day kept");
                day.update(file, tail)?;
                current = Some(());
            } else if !self.days.contains_key(file) {
                match lasting.then(|| super::day_index::load(path, file)).flatten() {
                    Some(day) => indexed.push((file.clone(), day)),
                    None => {
                        let day = past(path, file, lasting)?;
                        self.days.insert(file.clone(), day);
                    }
                }
            }
        }
        if !indexed.is_empty() {
            if !self.checked {
                indexed = self.check(path, indexed)?;
            }
            self.days.extend(indexed);
        }
        let today_day = current.and(self.today.as_ref()).map(|(_, _, day)| day);
        let days: Vec<&Day> = files
            .iter()
            .filter(|file| **file != today)
            .filter_map(|file| self.days.get(file))
            .chain(today_day)
            .collect();
        let readings = days.iter().flat_map(|day| day.readings.iter());
        let week = super::readings::week(reading, now);
        let spans = super::report::spans(readings.clone(), week, resets);
        let periods = super::report::boundaries(&spans, week);
        let mut entries: Vec<_> = if cut.with_windows { readings.cloned().collect() } else { Vec::new() };
        let mut cuts = periods.clone();
        cuts.extend([now - SignedDuration::from_hours(24), week.start, week.end.max(now)]);
        cuts.extend_from_slice(cut.extra);
        for day in days {
            day.summaries(&cuts, &periods, &mut entries);
        }
        entries.sort_by_key(Entry::at);
        Ok(Rows { entries, spans, boundaries: periods, with_windows: cut.with_windows })
    }

    /// Holds one of the days just read from the index of the ledger at
    /// `path`, `indexed`, against its file: the days to take, those read
    /// from the index where they agree, else every one of them read from its
    /// file, the index put aside. Nothing of them is taken where a read
    /// fails, and the next report holds one of them against its file again.
    fn check(&mut self, path: &Path, indexed: Vec<(PathBuf, Day)>) -> io::Result<Vec<(PathBuf, Day)>> {
        let picked = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.subsec_nanos() as usize);
        let (file, day) = &indexed[picked % indexed.len()];
        if super::day_index::same(day, &Day::read(file)?) {
            super::day_index::CHECKED.add(1);
            self.checked = true;
            return Ok(indexed);
        }
        super::day_index::DIFFERED.add(1);
        super::day_index::discard(path);
        self.distrusted = true;
        self.checked = true;
        indexed
            .into_iter()
            .map(|(file, _)| {
                let day = Day::read(&file)?;
                Ok((file, day))
            })
            .collect()
    }
}

/// The past day of the file `file` of the ledger at `path`, read from it,
/// and indexed beside the ledger where `lasting`: an index that cannot be
/// kept leaves the next life of the book reading the file, as before.
fn past(path: &Path, file: &Path, lasting: bool) -> io::Result<Day> {
    // Its stamp before its rows: a row written meanwhile leaves the index
    // one of a file that has changed since, which is read again.
    let stamp = lasting.then(|| super::day_index::stamp(file).ok()).flatten();
    let day = Day::read(file)?;
    if let Some(stamp) = stamp {
        let _ = super::day_index::save(path, file, &day, stamp);
    }
    Ok(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of two models, two people and dollars or tokens, their moments
    /// out of order as a ledger's rows can be.
    fn rows(count: usize) -> Vec<Entry> {
        let base = Timestamp::from_second(1_800_000_000).unwrap();
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let who = |n: u64| {
            n.is_multiple_of(3).then(|| HubAccount {
                hub: "w-4ecf5e28c4da2e66".parse().unwrap(),
                account: format!("a{}", n % 2).parse().unwrap(),
            })
        };
        (0..count)
            .map(|_| {
                let at = base + SignedDuration::from_secs((next() % 86_400) as i64);
                let model = if next().is_multiple_of(2) { "one" } else { "two" }.to_string();
                if next().is_multiple_of(4) {
                    Entry::Cost { at, who: who(next()), model, usd: Usd(next() % 1000) }
                } else {
                    let tokens = Tokens { input: next() % 5000, output: next() % 900, ..Tokens::default() };
                    Entry::Tokens { at, who: who(next()), with: Vec::new(), model, tokens, key: None, call: None }
                }
            })
            .collect()
    }

    fn drawn(day: &Day) -> String {
        serde_json::to_string(
            &day.groups.iter().map(|(key, group)| (key, &group.who, &group.points)).collect::<Vec<_>>(),
        )
        .unwrap()
    }

    #[test]
    fn a_day_read_on_is_the_day_read_whole() {
        let all = rows(600);
        let whole = Day::new(&all);
        for split in [0, 1, 37, 300, 599, 600] {
            let mut read_on = Day::new(&all[..split]);
            read_on.extend(&all[split..]);
            assert_eq!(drawn(&read_on), drawn(&whole), "split at {split}");
        }
        // In order, as a day is nearly always written: summed on, not again.
        let mut sorted = all.clone();
        sorted.sort_by_key(Entry::usage_at);
        let mut read_on = Day::new(&sorted[..250]);
        read_on.extend(&sorted[250..]);
        assert_eq!(drawn(&read_on), drawn(&Day::new(&sorted)));
    }
}
