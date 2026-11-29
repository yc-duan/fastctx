//! A machine's measures of its own work a day at a time, as `fastctx doctor
//! checks <machine>` tells them (`fastctx_types::checks::Day`): what each
//! kind of lock was held for, what each database wrote and read, which work
//! wrote most and how often it waited for the disk, and how much content
//! it made. `--json` gives every figure.

use fastctx_types::checks::{Day, Spread};

/// Kinds of lock, databases' tables and kinds of work told for each day.
const SHOWN: usize = 8;

pub(super) fn told(days: &[Day], bounds_us: &[u64]) -> String {
    if days.is_empty() {
        return String::new();
    }
    let mut text = String::from("measured, a day at a time (UTC):\n");
    for day in days {
        text.push_str(&format!("  {}\n", day.day));
        let mut holds: Vec<_> = day.holds.iter().collect();
        holds.sort_by(|a, b| b.1.sum_us.cmp(&a.1.sum_us));
        if !holds.is_empty() {
            let shown: Vec<String> = holds
                .iter()
                .take(SHOWN)
                .map(|(name, spread)| format!("{name} {}", spread_of(spread, bounds_us)))
                .collect();
            text.push_str(&format!("    locks held (times, median, 99th, longest): {}\n", shown.join("; ")));
        }
        if !day.held_through.is_empty() {
            let shown: Vec<String> = day.held_through.iter().map(|(key, count)| format!("{key} {count}")).collect();
            text.push_str(&format!("    held through by design: {}\n", shown.join(", ")));
        }
        for (file, database) in &day.databases {
            if database.writes + database.commits + database.read_pages == 0 {
                continue;
            }
            let page = database.page_bytes.max(1);
            let mut rows: Vec<_> = database.rows.iter().collect();
            rows.sort_by(|a, b| b.1.cmp(a.1));
            let rows: Vec<String> = rows.iter().take(SHOWN).map(|(table, count)| format!("{table} {count}")).collect();
            text.push_str(&format!(
                "    {file}: {} writes in {} commits (commit {}), {} logged, {} read{}\n",
                database.writes,
                database.commits,
                spread_of(&database.commit, bounds_us),
                bytes(database.log_pages * page),
                bytes(database.read_pages * page),
                if rows.is_empty() { String::new() } else { format!("; rows changed: {}", rows.join(", ")) }
            ));
        }
        if !day.writers.is_empty() {
            let shown: Vec<String> = day
                .writers
                .iter()
                .take(SHOWN)
                .map(|writer| format!("{} {} ({} waited)", writer.what, writer.writes, writer.disk_waits))
                .collect();
            text.push_str(&format!("    most writes (of them waited for the disk): {}\n", shown.join("; ")));
        }
        if day.frame_bytes + day.object_bytes > 0 {
            text.push_str(&format!(
                "    content made: {} of frames, {} of objects\n",
                bytes(day.frame_bytes),
                bytes(day.object_bytes)
            ));
        }
        if !day.owner_counts.is_empty() || !day.owner_times.is_empty() {
            let mut shown: Vec<String> =
                day.owner_counts.iter().map(|(name, count)| format!("{name} {count}")).collect();
            shown.extend(
                day.owner_times.iter().map(|(name, spread)| format!("{name} {}", spread_of(spread, bounds_us))),
            );
            text.push_str(&format!("    owners: {}\n", shown.join("; ")));
        }
    }
    text
}

/// A spread as `times, median, 99th, longest`, the times in milliseconds;
/// `times, mean, longest` where its buckets are not kept.
fn spread_of(spread: &Spread, bounds_us: &[u64]) -> String {
    let ms = |us: u64| format!("{:.1} ms", us as f64 / 1000.0);
    match (spread.percentile(bounds_us, 0.5), spread.percentile(bounds_us, 0.99)) {
        (Some(median), Some(high)) => format!("{}, {}, {}, {}", spread.count, ms(median), ms(high), ms(spread.max_us)),
        _ => format!(
            "{}, mean {}, longest {}",
            spread.count,
            ms(spread.sum_us.checked_div(spread.count).unwrap_or(0)),
            ms(spread.max_us)
        ),
    }
}

fn bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= 1024.0 * MIB { format!("{:.1} GiB", value / (1024.0 * MIB)) } else { format!("{:.1} MiB", value / MIB) }
}
