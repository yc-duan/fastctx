//! Live output keeps a bounded tail. A reader exploring another page
//! can return to it without racing a second request against the stream.
use super::Viewer;

const WINDOW_BYTES: usize = 8 * 1024 * 1024;

impl Viewer {
    pub(crate) fn output_copy(&self) -> Self {
        let mut copy = Self::new("", "");
        copy.first = self.first;
        copy.lines.clone_from(&self.lines);
        copy.wrap = self.wrap;
        copy.left = self.left;
        copy
    }

    pub(crate) fn inherit_view(&mut self, previous: &Self) {
        self.left = previous.left;
        self.wrap = previous.wrap;
    }

    pub(crate) fn at_head(&self) -> bool {
        self.top == (0, 0)
    }

    /// Keep the target line even if it alone exceeds the window.
    pub(crate) fn bound(&mut self, count: usize, target: Option<usize>) {
        if self.lines.is_empty() {
            return;
        }
        let center = target.unwrap_or(usize::MAX).saturating_sub(self.first).min(self.lines.len() - 1);
        let (mut low, mut high) = (center, center + 1);
        let mut bytes = self.lines[center].len();
        while high - low < count && bytes < WINDOW_BYTES {
            let before = low > 0 && (high == self.lines.len() || center - low < (high - center).div_ceil(2));
            if !before && high == self.lines.len() {
                break;
            }
            let line = if before { low - 1 } else { high };
            bytes = bytes.saturating_add(self.lines[line].len());
            if bytes > WINDOW_BYTES {
                break;
            }
            if before {
                low -= 1;
            } else {
                high += 1;
            }
        }
        self.lines.truncate(high);
        if low > 0 {
            self.lines.drain(..low);
            self.first += low;
            self.top.0 = self.top.0.saturating_sub(low);
        }
    }
}
