//! Conditional chart reads. A day written late, a reset cutting an older
//! hour, and a change in the reader's projection must all invalidate reuse.

use fastctx_types::usage::{UsageHistory, UsageReport};
use jiff::Timestamp;
use sha2::{Digest, Sha256};

/// Only compare the history after filtering and recomputing its boundaries.
/// Keep the rolling last 24 hours out of the digest for the entire UTC day.
pub(crate) fn prepare(report: &mut UsageReport, known: &str) {
    let previous_day = (Timestamp::now().as_second().div_euclid(86_400) - 1) * 86_400;
    let rows = report.hours.partition_point(|hour| hour.at.as_second() < previous_day);
    if rows < 24 || rows > u32::MAX as usize {
        return;
    }
    let mut hash = Sha256::new();
    // Hour rows refer to people by position. The mapping is part of the data.
    for person in &report.people {
        serde_json::to_writer(&mut hash, &person.account).expect("accounts serialize");
        hash.update([0xff]);
    }
    for hour in &report.hours[..rows] {
        hash.update(hour.at.as_nanosecond().to_le_bytes());
        hash.update(hour.person.to_le_bytes());
        hash.update(hour.sum.tokens.to_le_bytes());
        for amount in [hour.sum.usd, hour.sum.credits, hour.fable] {
            hash.update([u8::from(amount.is_some())]);
            hash.update(amount.unwrap_or_default().0.to_le_bytes());
        }
    }
    let digest = format!("{:x}", hash.finalize());
    let reused = known == digest;
    if reused {
        report.hours.drain(..rows);
        fastctx_platform::readings::counter("usage.chart.reused_rows").add(rows as u64);
    }
    report.history = Some(UsageHistory { digest, rows: rows as u32, reused });
}
