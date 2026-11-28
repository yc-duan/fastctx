//! How much content this process made: the bodies of the frames it committed
//! and the bytes of the objects it began to keep (`content.frame_bytes`,
//! `content.object_bytes`). What its databases read and wrote for it is set
//! against these to tell how much each byte of content costs.

use fastctx_platform::readings::{Counter, counter};
use std::sync::LazyLock;

static FRAMES: LazyLock<&'static Counter> = LazyLock::new(|| counter("content.frame_bytes"));
static OBJECTS: LazyLock<&'static Counter> = LazyLock::new(|| counter("content.object_bytes"));

/// A frame's body of `bytes` was committed.
pub(super) fn frame(bytes: usize) {
    FRAMES.add(u64::try_from(bytes).unwrap_or(u64::MAX));
}

/// An object of `bytes` began to be kept.
pub(super) fn object(bytes: u64) {
    OBJECTS.add(bytes);
}
