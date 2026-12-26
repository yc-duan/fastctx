//! Cheap, read-only setup hints for visible rows in the computer picker.
//! Nothing here starts the desktop app, enumerates windows or reserves input.
//! A model action always checks again inside the interactive session.

use fastctx_platform::sync::Mutex;
use fastctx_types::desktop::{Answer, Issue};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;

#[derive(Default)]
pub(super) struct Setup {
    cached: Mutex<Option<Sample>>,
}

struct Sample {
    at: Instant,
    result: Arc<OnceCell<Result<(), Issue>>>,
}

impl Setup {
    pub(super) async fn check(&self, root: &std::path::Path) -> Answer {
        let result = {
            let mut cached = self.cached.lock();
            if cached.as_ref().is_none_or(|s| s.at.elapsed() >= Duration::from_secs(15)) {
                *cached = Some(Sample { at: Instant::now(), result: Arc::default() });
            }
            cached.as_ref().expect("setup sample").result.clone()
        };
        let checked = result.get_or_init(|| super::session::probe(root.to_path_buf())).await;
        match checked {
            Ok(()) => Answer::Configured,
            Err(why) => why.answer(),
        }
    }
}
