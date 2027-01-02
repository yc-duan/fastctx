//! Transfer a sealed packet, not a general-purpose filesystem or RPC.
//! Sequential records avoid a round trip per small file. A receiver can
//! resume within one file. Tree hashes in the signed manifest remain the
//! authority; transport progress alone is never an installation receipt.
mod contents;
mod receive;
use super::*;
use fastctx_net::login_transfer::direct::Channel;
use managed::Bound;
use std::io::{self, BufReader, BufWriter, Read, Write};

const PIECE: usize = 512 * 1024;
const CONTROL: usize = 384 * 1024;
const MANIFEST: usize = 64 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "request", rename_all = "snake_case")]
pub(super) enum Request {
    Download,
    Decision { receipt: Signed },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "status", rename_all = "snake_case")]
enum Opening {
    Offer { offer: Signed, length: u64 },
    Refused { reason: String },
}

pub(super) fn refuse(channel: &mut Channel, message: &str) -> Result<()> {
    put(channel, &Opening::Refused { reason: message.chars().take(1200).collect() })?;
    channel.flush()?;
    Ok(())
}

pub(super) enum Received {
    Complete,
    Refused(String),
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    pub entries: u64,
    pub offset: u64,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    path: Vec<u8>,
    /// None is a directory. A zero-byte file is Some(0).
    size: Option<u64>,
    executable: bool,
    seconds: i64,
    nanos: u32,
}

pub(super) fn put<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= CONTROL, "oversized transfer record");
    writer.write_all(&(bytes.len() as u32).to_be_bytes())?;
    writer.write_all(&bytes)?;
    Ok(())
}

pub(super) fn get<R: Read, T: serde::de::DeserializeOwned>(reader: &mut R) -> Result<T> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let size = u32::from_be_bytes(length) as usize;
    ensure!(size <= CONTROL, "oversized transfer record");
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn send(
    local: &Local,
    channel: &mut Channel,
    job: &state::Job,
    progress: impl FnMut(&Cursor, u64) -> Result<()>,
) -> Result<()> {
    let ticket = job.ticket()?;
    ensure!(state::pending(local)?.as_deref() == Some(&ticket.operation), "the source fence changed");
    let manifest = manifest(&job.packet, &ticket)?;
    let raw = fastctx_platform::durable_file::read_bounded(&job.packet.join("manifest.json"), MANIFEST as u32)?;
    ensure!(Digest(sha256(&raw)) == ticket.manifest, "the source manifest changed");
    put(channel, &Opening::Offer { offer: job.offer.clone(), length: raw.len() as u64 })?;
    channel.write_all(&raw)?;
    channel.flush()?;
    let first: Cursor = get(channel)?;
    let mut output = BufWriter::with_capacity(PIECE, channel);
    contents::send(&mut output, &job.packet, &manifest, first, progress)?;
    put(&mut output, &Option::<Header>::None)?;
    output.flush()?;
    Ok(())
}

pub(super) fn fetch(
    local: &Local,
    move_: &Bound,
    packet: &Path,
    mut channel: Channel,
    progress: impl FnMut(&Cursor, u64) -> Result<()>,
) -> Result<Received> {
    put(&mut channel, &Request::Download)?;
    channel.flush()?;
    let (offer, length) = match get::<_, Opening>(&mut channel)? {
        Opening::Offer { offer, length } => (offer, length),
        Opening::Refused { reason } => return Ok(Received::Refused(reason)),
    };
    let ticket = local.verify(&offer, true)?;
    move_.check_ticket(&ticket)?;
    files::directory(packet)?;
    if let Some(previous) = files::optional::<Signed>(&packet.join("offer.json"))? {
        ensure!(previous == offer, "a different packet is already here");
    } else {
        ensure!(fs::read_dir(packet)?.next().is_none(), "transfer directory already in use");
        files::write(&packet.join("offer.json"), &offer)?;
    }
    ensure!(length <= MANIFEST as u64, "oversized login manifest");
    let mut raw = vec![0; length as usize];
    channel.read_exact(&mut raw)?;
    ensure!(Digest(sha256(&raw)) == ticket.manifest, "the manifest is not the signed one");
    fastctx_platform::publish(&packet.join("manifest.json"), &raw, fastctx_platform::Permissions::Private)?;
    drop(raw);
    let manifest = manifest(packet, &ticket)?;
    let files =
        manifest.trees.values().try_fold(0u64, |sum, t| sum.checked_add(t.files)).context("invalid file count")?;
    let total =
        manifest.trees.values().try_fold(0u64, |sum, t| sum.checked_add(t.bytes)).context("invalid byte count")?;
    ensure!(files < 2_000_000, "the packet exceeds the transfer file limit");
    let cursor: Cursor = files::optional(&packet.join("incoming.json"))?.unwrap_or_default();
    ensure!(
        cursor.bytes <= total && cursor.files <= files && cursor.offset <= cursor.bytes,
        "invalid incoming checkpoint"
    );
    files::space(packet, capacity::arrival(&manifest, true, Some(total - cursor.bytes)))?;
    put(&mut channel, &cursor)?;
    channel.flush()?;
    let mut input = BufReader::with_capacity(PIECE, channel);
    receive::copy(&mut input, packet, cursor, total, files, progress)?;
    scope::packet(packet, &manifest)?;
    Ok(Received::Complete)
}

pub(super) fn answer(mut channel: Channel, receipt: Signed) -> Result<()> {
    put(&mut channel, &Request::Decision { receipt })?;
    channel.flush()?;
    ensure!(get::<_, bool>(&mut channel)?, "the source did not acknowledge the receipt");
    Ok(())
}

struct Checkpoint {
    bytes: u64,
    entries: u64,
    time: std::time::Instant,
}
impl Checkpoint {
    fn at(cursor: &Cursor) -> Self {
        Self { bytes: cursor.bytes, entries: cursor.entries, time: std::time::Instant::now() }
    }
    fn due(&self, cursor: &Cursor) -> bool {
        cursor.entries.saturating_sub(self.entries) >= 1024
            || cursor.bytes.saturating_sub(self.bytes) >= (64 << 20)
            || self.time.elapsed().as_secs() >= 3
    }
}
