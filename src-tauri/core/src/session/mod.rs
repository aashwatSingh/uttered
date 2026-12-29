//! One dictation at a time: the rules ([`machine`]) and the thread that runs them ([`runner`]).
//! And whether the person can be there at all ([`presence`]).
pub mod machine;
pub mod presence;
pub mod runner;

pub use machine::{Copy, Effect, Event, Machine, Now, Outcome, Slot, Tag};
pub use runner::{Handle, Ports};
