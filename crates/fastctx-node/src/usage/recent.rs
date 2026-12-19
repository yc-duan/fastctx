//! The rolling eight-day spending index, populated only by committed rows.
use fastctx_types::access::HubAccount;
use fastctx_types::usage::Usd;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Charge {
    pub at: Timestamp,
    pub who: Option<HubAccount>,
    pub fable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub credits: bool,
    pub usd: Usd,
}
