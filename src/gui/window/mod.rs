//! The window and how the interface is laid out in it, with the system's controls, and on phones the
//! panes and the Back gesture.

#[cfg(not(desktop))]
pub(super) mod back;
pub(super) mod desktop;
#[cfg(desktop)]
pub(super) mod geometry;
pub(super) mod layout;
#[cfg(not(desktop))]
pub(super) mod panes;
