//! A mark that a piece of work is under way, such as a flag that keeps a
//! second one from starting, taken off however the work ends: done, failed,
//! or stopped on a fault. Taken off only where the work ends well, a fault
//! in it leaves the mark for good, and nothing of the kind is done again
//! until the process starts anew.

/// Takes its mark off when told to, or else when dropped.
pub struct Marked<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Marked<F> {
    /// The mark that `take_off` takes off.
    pub fn new(take_off: F) -> Self {
        Self(Some(take_off))
    }

    /// Takes the mark off now; dropped later, it does nothing more.
    pub fn take_off(&mut self) {
        if let Some(take_off) = self.0.take() {
            take_off();
        }
    }

    /// The work took the mark off itself, together with what it wrote:
    /// nothing more is done.
    pub fn disarm(mut self) {
        self.0 = None;
    }
}

impl<F: FnOnce()> Drop for Marked<F> {
    fn drop(&mut self) {
        self.take_off();
    }
}
