//! Verify and fill an entire transferred prefix before opening its successor.
use super::*;

fn part(input: &mut impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut n = [0; 4];
    input.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n) as usize;
    ensure!(n <= limit, "oversize transfer frame");
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn restore(library: &Library, dir: &Path, file: &Path, release: &v2::Release, holding: i64) -> Result<()> {
    let (scope, name) = (&release.scope, &release.stream);
    let mut input = BufReader::new(disk::open_regular(file)?);
    let mut back = library.begin_backfill(scope, name, holding)?;
    let mut at = 0;
    let mut chain = [0; 32];
    let mut seen = BTreeSet::new();
    while at < release.next {
        let raw = v2::RawFrame {
            header: part(&mut input, 1 << 16)?,
            signature: part(&mut input, 64)?,
            body: part(&mut input, 2 << 20)?,
            objects: Vec::new(),
        };
        let header = Header::decode(&raw.header).map_err(anyhow::Error::msg)?;
        ensure!(
            header.scope == *scope
                && header.stream == *name
                && header.first == at
                && header.count > 0
                && header.previous == chain
                && DeviceKeys.verify(&header, &raw.header, &raw.signature),
            "bad frame in {name} at {at}"
        );
        let mut leases = vec![];
        for record in v2::open(&header, &raw.body).map_err(anyhow::Error::msg)? {
            if let fastctx_content::State::Is { objects, .. } = record.record.state {
                for expected in objects {
                    if !seen.insert(expected.hash) {
                        continue;
                    }
                    let mut content = disk::open_regular(object_path(dir, &expected.hash))?;
                    let lease = library.put(&mut content, "login-transfer", v2::LEASE)?;
                    ensure!(lease.object == expected, "wrong object in {name} at {at}");
                    object(library, &expected.hash, std::io::sink())?;
                    leases.push(lease);
                }
            }
        }
        at += u64::from(header.count);
        chain = header.chain();
        if back.is_some_and(|range| header.first < range.through) {
            use v2::Backfilled;
            match library.import_backfill(scope, raw, &DeviceKeys, holding)? {
                Backfilled::Already | Backfilled::Applied { .. } => {}
                Backfilled::Whole => back = None,
                other => bail!("cannot fill the beginning of {name}: {other:?}"),
            }
        } else {
            match library.import(scope, raw, &DeviceKeys, v2::Holder::Hub, holding)? {
                v2::Imported::Already | v2::Imported::Applied { .. } => {}
                other => bail!("cannot install {name} at {}: {other:?}", header.first),
            }
        }
        for lease in leases {
            library.release(lease)?;
        }
    }
    ensure!(
        input.read(&mut [0])? == 0 && at == release.next && chain == release.head,
        "the stream differs from its signed checkpoint"
    );
    ensure!(
        library.holding(scope)? == Some(holding) && library.begin_backfill(scope, name, holding)?.is_none(),
        "the receiving copy changed or has a history gap"
    );
    if at != 0 {
        ensure!(
            library.standing(scope)?.iter().any(|(s, n, h)| s == name && *n + 1 == at && *h == chain),
            "the local cursor differs from the release"
        );
    }
    library.settle_for_handoff()?;
    Ok(())
}
