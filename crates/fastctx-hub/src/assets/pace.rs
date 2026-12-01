//! How soon a device is given another stream's succession whole: no sooner
//! than the bytes of the one before take at a set rate. A device that asks
//! with no mark of what it holds — one of a release before, or one that holds
//! nothing yet — is answered whole every time; many of them asking after
//! every few records fill the hub's line with the same facts. Each device
//! waits its own turn here, in the order it asked and holding nothing of the
//! hub's meanwhile, so what it is given whole comes at a rate the line bears
//! and every asking is answered in its turn.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The bytes of whole successions a device is given a second, over time.
const RATE: u64 = 32 << 10;
/// The longest an asking waits its turn: its asker gives up within a minute.
const WAITS: Duration = Duration::from_secs(25);
/// Devices kept before those whose turn came long ago are let go.
const KEPT: usize = 4096;

/// What an asker is told whose turn is not within the wait: it asks again.
pub(crate) const PACED: &str =
    "this device was given a stream's whole succession lately and is given the next in a while: it is asked for again";

#[derive(Default)]
pub(crate) struct Pace {
    devices: Mutex<HashMap<[u8; 32], Arc<Device>>>,
}

#[derive(Default)]
struct Device {
    /// One asking of the device at a time, in the order they came.
    turn: Arc<tokio::sync::Mutex<()>>,
    /// When the next whole succession may begin.
    next: Mutex<Option<Instant>>,
}

/// A device's turn to be answered whole, held until the answer is made.
pub(crate) struct Turn(#[allow(dead_code)] tokio::sync::OwnedMutexGuard<()>);

impl Pace {
    fn device(&self, key: &[u8; 32]) -> Arc<Device> {
        let mut devices = self.devices.lock();
        if devices.len() >= KEPT {
            let now = Instant::now();
            devices
                .retain(|_, device| Arc::strong_count(device) > 1 || device.next.lock().is_some_and(|next| next > now));
        }
        devices.entry(*key).or_default().clone()
    }

    /// Waits the device's turn to be answered whole: after the askings of
    /// it that came before, and no sooner than what it was last given
    /// allows. Refused where that is further off than an asker waits.
    pub(crate) async fn turn(&self, key: &[u8; 32]) -> Result<Turn, String> {
        let device = self.device(key);
        let asked = Instant::now();
        let Ok(turn) = tokio::time::timeout(WAITS, device.turn.clone().lock_owned()).await else {
            return Err(PACED.into());
        };
        let next = *device.next.lock();
        if let Some(next) = next
            && next > Instant::now()
        {
            if next.duration_since(asked) > WAITS {
                return Err(PACED.into());
            }
            tokio::time::sleep_until(next.into()).await;
        }
        Ok(Turn(turn))
    }

    /// Whether the device may be given a whole succession now, without
    /// waiting: asked of one that gave a mark and is found to hold other
    /// facts than the stream's.
    pub(crate) fn free(&self, key: &[u8; 32]) -> bool {
        let device = self.devices.lock().get(key).cloned();
        device.is_none_or(|device| device.next.lock().is_none_or(|next| next <= Instant::now()))
    }

    /// The device was given a whole succession of `bytes`: the next begins
    /// no sooner than these take at the rate.
    pub(crate) fn gave(&self, key: &[u8; 32], bytes: usize) {
        let device = self.device(key);
        let mut next = device.next.lock();
        let from = next.map_or_else(Instant::now, |next| next.max(Instant::now()));
        *next = Some(from + Duration::from_millis(bytes as u64 * 1000 / RATE));
    }
}

/// The bytes of a succession given whole, about as its answer is encoded;
/// none for an answer that gives no fact.
pub(crate) fn whole(reply: &fastctx_types::assets::Reply) -> Option<usize> {
    let fastctx_types::assets::Reply::Succession { epochs, gaps, unchanged: None, .. } = reply else { return None };
    let facts = epochs.len() + gaps.len();
    (facts > 0).then(|| {
        let raw: usize = epochs.iter().chain(gaps).map(|fact| fact.fact.0.len() + fact.word.0.len()).sum();
        raw.div_ceil(3) * 4 + facts * 24 + 64
    })
}
