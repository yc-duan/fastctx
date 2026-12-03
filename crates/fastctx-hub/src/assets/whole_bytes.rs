//! What a stream's succession given whole comes to on the control
//! connection. It sends an answer longer than a frame in parts and refuses
//! one whose JSON is longer than `fastctx_net::wire::PARTS_AT_MOST`
//! (`outq::answers::frames`); the answer is reckoned here from how many
//! facts it holds and how long they are, so that one it would refuse is
//! refused before any fact is read, witnessed, signed or serialized.

use fastctx_content::v2::{Extent, Signed};
use fastctx_net::sign::HUB_WORD_BYTES;
use fastctx_net::wire::Told;
use fastctx_types::assets::{Bytes, Fact, Reply};
use std::sync::OnceLock;

/// The length of `bytes` bytes in standard base64, padded.
fn base64_len(bytes: u64) -> u64 {
    bytes.div_ceil(3) * 4
}

/// The bytes of the JSON `frames` measures of a succession answered whole
/// with facts of `extent` and no mark of them: what it refuses an answer by.
pub(crate) fn whole_bytes(extent: &Extent) -> u64 {
    let (empty, fact) = *shape();
    let word = base64_len(HUB_WORD_BYTES as u64);
    let list = |count: u64, text: u64| if count == 0 { 0 } else { count * (fact + word) + text + (count - 1) };
    empty + list(extent.epochs, extent.epoch_text) + list(extent.gaps, extent.gap_text)
}

/// The extent of facts already read.
pub(crate) fn extent_of(epochs: &[Signed], gaps: &[Signed]) -> Extent {
    let text = |facts: &[Signed]| facts.iter().map(|signed| base64_len(signed.fact.len() as u64)).sum();
    Extent { epochs: epochs.len() as u64, epoch_text: text(epochs), gaps: gaps.len() as u64, gap_text: text(gaps) }
}

/// The JSON of the answer holding no fact, and of one fact of no bytes.
fn shape() -> &'static (u64, u64) {
    static SHAPE: OnceLock<(u64, u64)> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let empty: Result<Told, String> = Ok(Told::Assets {
            reply: Reply::Succession { epochs: Vec::new(), gaps: Vec::new(), mark: None, unchanged: None },
        });
        let fact = Fact { fact: Bytes(Vec::new()), word: Bytes(Vec::new()) };
        let length = |json: serde_json::Result<Vec<u8>>| json.map_or(0, |json| json.len() as u64);
        (length(serde_json::to_vec(&empty)), length(serde_json::to_vec(&fact)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain xorshift: the same facts each run.
    struct Draw(u64);
    impl Draw {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn bytes(&mut self, length: usize) -> Vec<u8> {
            (0..length).map(|_| self.next() as u8).collect()
        }
        fn facts(&mut self, count: u64) -> Vec<Signed> {
            (0..count)
                .map(|_| {
                    let length = (self.next() % 720) as usize;
                    Signed { fact: self.bytes(length), signature: Vec::new() }
                })
                .collect()
        }
    }

    /// The reckoning is the length of the JSON `frames` measures, the words
    /// of the hub's length, over facts of many lengths and counts.
    #[test]
    fn reckons_the_json_frames_measures() {
        let mut draw = Draw(0x2545_f491_4f6c_dd1d);
        for round in 0..300u64 {
            let (epochs, gaps) = match round {
                0 => (0, 0),
                1 => (1, 0),
                2 => (0, 1),
                _ => (draw.next() % 60, draw.next() % 6),
            };
            let (epochs, gaps) = (draw.facts(epochs), draw.facts(gaps));
            let extent = extent_of(&epochs, &gaps);
            let mut given = |facts: &[Signed]| {
                facts
                    .iter()
                    .map(|signed| Fact { fact: Bytes(signed.fact.clone()), word: Bytes(draw.bytes(HUB_WORD_BYTES)) })
                    .collect()
            };
            let answer: Result<Told, String> = Ok(Told::Assets {
                reply: Reply::Succession { epochs: given(&epochs), gaps: given(&gaps), mark: None, unchanged: None },
            });
            let measured = serde_json::to_string(&answer).unwrap().len() as u64;
            assert_eq!(whole_bytes(&extent), measured, "round {round}: {extent:?}");
        }
    }
}
