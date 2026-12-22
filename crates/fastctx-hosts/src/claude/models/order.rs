//! The host's picker order is intentional, including pinned models.
//! For remaining releases compare versions only within the same family.

use super::{Catalog, ModelOffer};

pub(super) fn arrange(rows: &mut [ModelOffer], catalog: Option<&Catalog>) {
    let mut first = 0;
    for host in catalog.into_iter().flat_map(|catalog| &catalog.models) {
        if let Some(index) = rows[first..].iter().position(|m| m.id == host.id) {
            rows[first..=first + index].rotate_right(1);
            first += 1;
        }
    }
    // Keep the slots of unrelated families and provider-specific IDs.
    let rest = &mut rows[first..];
    for family in ["opus", "sonnet", "haiku", "fable"] {
        let mut slots = Vec::new();
        for (index, row) in rest.iter().enumerate() {
            let Some(release) = version(&row.id, family) else { continue };
            slots.push((index, release));
        }
        // A stable insertion into the family's own positions. No model
        // descriptions or capability vectors need to be copied.
        for i in 1..slots.len() {
            let mut j = i;
            while j > 0 && slots[j - 1].1 < slots[j].1 {
                rest.swap(slots[j - 1].0, slots[j].0);
                let (left, right) = slots.split_at_mut(j);
                std::mem::swap(&mut left[j - 1].1, &mut right[0].1);
                j -= 1;
            }
        }
    }
}

fn version(id: &str, family: &str) -> Option<(u32, u32)> {
    let number = |s: &str| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten();
    let mut fields = id.strip_suffix("[1m]").unwrap_or(id).strip_prefix("claude-")?.split('-');
    if fields.next()? != family {
        return None;
    }
    let major = number(fields.next()?)?;
    let Some(minor) = fields.next() else { return Some((major, 0)) };
    // A dated release can omit the minor version, as in claude-opus-4-20250514.
    if minor.len() == 8 {
        return (number(minor).is_some() && fields.next().is_none()).then_some((major, 0));
    }
    let minor = number(minor)?;
    if let Some(date) = fields.next()
        && (date.len() != 8 || number(date).is_none() || fields.next().is_some())
    {
        return None;
    }
    Some((major, minor))
}
