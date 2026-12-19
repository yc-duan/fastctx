//! A minute of observations. Keep the bulk writes bounded and publish
//! the resulting account summaries only after the sample is stored.

use super::{
    AccountSync, Assets, BTreeMap, BTreeSet, DAY, Duration, MINUTE, MachineName, Tops, behind, body_libraries, io,
    kept, libraries_of, machines_of, now, params, reckon, synced,
};

const KEPT: i64 = 30 * DAY;
const EVERY: Duration = Duration::from_secs(60);
const POINTS_AT_ONCE: usize = 4096;

/// Samples every machine that reported, a minute at a time.
pub(crate) async fn every_minute(hub: std::sync::Weak<crate::Hub>) {
    loop {
        tokio::time::sleep(EVERY).await;
        let Some(running) = hub.upgrade() else { return };
        let log = running.log.clone();
        if let Err(error) = running.blocking(|hub| sample(&hub)).await {
            log.line(format_args!("sampling where machines stand in syncing: {error}"));
        }
    }
}

/// A minute's point for each machine that reported, in each owner library
/// it named; what is a day old folded into hours, and what is thirty days
/// old dropped; and what each account's machines amount to, told to them
/// when it changed.
fn sample(hub: &crate::Hub) -> io::Result<()> {
    let assets = &hub.assets;
    let now = now();
    let minute = now - now % MINUTE;
    let online: BTreeSet<MachineName> = hub.sessions().keys().cloned().collect();
    let store = hub.store();
    let directory = store.indexed();
    let (kept, gone) = kept(assets, &directory)?;
    let seen: Vec<String> = kept.keys().filter(|machine| online.contains(*machine)).map(ToString::to_string).collect();
    let mut points = Vec::with_capacity(POINTS_AT_ONCE);
    let mut tops = Tops::default();
    for (machine, kept) in kept.iter().filter(|(machine, _)| directory.member(machine).is_some()) {
        let on = online.contains(machine);
        for standing in &kept.report.owners {
            let behind = behind(tops.get(assets, &standing.owner), standing);
            points.push((machine.to_string(), standing.owner.clone(), behind as i64, i64::from(on)));
            if points.len() == POINTS_AT_ONCE {
                write_points(assets, minute, std::mem::take(&mut points))?;
            }
        }
    }
    if !points.is_empty() {
        write_points(assets, minute, points)?;
    }
    let mut summaries = BTreeMap::new();
    let bodies = body_libraries(assets, &directory)?;
    for account in &directory.all.accounts {
        let (mut devices, mut caught_up, mut worst) = (0, 0, 0);
        let libraries = libraries_of(&directory, &bodies, &account.name);
        // Every machine of the account counts, one that never reported among
        // those not caught up (I05).
        for member in machines_of(&directory, &account.name) {
            devices += 1;
            let Some(kept) = kept.get(&member.name) else { continue };
            let reckoned = reckon(assets, &mut tops, &libraries, kept);
            worst = worst.max(reckoned.behind);
            caught_up += u32::from(synced(kept, &reckoned, online.contains(&member.name), now));
        }
        if devices > 0 {
            summaries.insert(
                account.name.clone(),
                (
                    account.opened,
                    AccountSync { account: account.name.clone(), devices, synced: caught_up, behind: worst },
                ),
            );
        }
    }
    assets
        .control
        .write_now(512 + (seen.len() + gone.len()) * 64, move |c| {
            let mut saw = c.prepare_cached("UPDATE sync_reports SET seen = ?2 WHERE machine = ?1")?;
            for machine in &seen {
                saw.execute(params![machine, now])?;
            }
            for machine in &gone {
                c.prepare_cached("DELETE FROM sync_reports WHERE machine = ?1")?.execute([machine])?;
                c.prepare_cached("DELETE FROM sync_lag WHERE machine = ?1")?.execute([machine])?;
            }
            c.prepare_cached(
                "INSERT INTO sync_lag (machine, owner, grain, at, behind, online)
                 SELECT machine, owner, 1, at - at % 3600000, MAX(behind), MAX(online) FROM sync_lag
                 WHERE grain = 0 AND at < ?1 GROUP BY machine, owner, at - at % 3600000
                 ON CONFLICT (machine, grain, at, owner) DO UPDATE SET
                 behind = MAX(behind, excluded.behind), online = MAX(online, excluded.online)",
            )?
            .execute([now - DAY])?;
            c.prepare_cached("DELETE FROM sync_lag WHERE grain = 0 AND at < ?1")?.execute([now - DAY])?;
            c.prepare_cached("DELETE FROM sync_lag WHERE grain = 1 AND at < ?1")?.execute([now - KEPT])?;
            Ok(())
        })
        .map_err(io::Error::other)?;
    // The accounts whose machines amount to something else now are told.
    let summaries = std::sync::Arc::new(summaries);
    let before = std::mem::replace(&mut *assets.standing.summaries.lock(), summaries.clone());
    let changed = summaries
        .keys()
        .filter(|account| summaries.get(*account) != before.get(*account))
        .chain(before.keys().filter(|account| !summaries.contains_key(*account)));
    let told: BTreeSet<MachineName> =
        changed.flat_map(|account| machines_of(&directory, account)).map(|member| member.name.clone()).collect();
    drop(store);
    if !told.is_empty() {
        hub.views_changed_for(&told);
    }
    Ok(())
}

fn write_points(assets: &Assets, minute: i64, batch: Vec<(String, String, i64, i64)>) -> io::Result<()> {
    assets
        .control
        .write_now(512 + batch.len() * 128, move |c| {
            let mut point = c.prepare_cached(
                "INSERT INTO sync_lag (machine, owner, grain, at, behind, online) VALUES (?1, ?2, 0, ?3, ?4, ?5)
                     ON CONFLICT (machine, grain, at, owner) DO UPDATE SET
                     behind = MAX(behind, excluded.behind), online = MAX(online, excluded.online)",
            )?;
            for (machine, owner, behind, on) in &batch {
                point.execute(params![machine, owner, minute, behind, on])?;
            }
            Ok(())
        })
        .map_err(io::Error::other)
}
