//! What the terminal interface leaves to the program that ran it, once it
//! has closed: what cannot be done while it is open.

/// Done by the program that ran the interface, after it closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Take Fastctx off this computer, with everything it wrote where
    /// `everything` says so: the uninstaller ends every Fastctx program
    /// here, and the interface is one of them.
    Uninstall { everything: bool },
}
