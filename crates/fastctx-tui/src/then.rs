//! What the terminal interface leaves to the program that ran it, once it
//! has closed: what cannot be done while it is open.

/// Done by the program that ran the interface, after it closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    /// Take Fastctx off this computer if the list confirmed in the terminal
    /// still describes this installation.
    Uninstall(Box<fastctx_types::uninstall::Plan>),
}
