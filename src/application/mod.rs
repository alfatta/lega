//! Application layer: state and coordination that sit between the domain
//! model and the user interface.
//!
//! - [`progress`] holds the thread-safe progress and cancellation state that
//!   long-running background jobs share with the UI.
//! - [`workspace`] is the state of exploring one finished scan: which folder
//!   is open and which item is selected.
//!
//! Nothing here depends on the UI toolkit, so the rules can be unit tested.

pub mod progress;
pub mod workspace;
