//! One person, on however many devices they have. See `docs/identity.md`.
//!
//! - [`words`]: twelve words that are the master key. Shown once, never kept.
//! - [`list`]: the signed note that says "these devices are me".
//! - [`identity`]: what one device keeps, and what it can do with it.
//! - [`link`]: making another device yours.
//! - [`friends`], [`befriend`] and [`online`]: other people.
//! - [`wake`]: ringing a phone on which Spacetime isn't open.
//! - [`sync`]: telling each other about changes to the list.
//! - [`qr`]: link codes as pictures.
//! - [`account`]: all of it, as something for an interface to show.

pub mod account;
mod befriend;
mod friends;
pub mod identity;
pub mod link;
pub mod list;
mod online;
pub mod qr;
mod sync;
mod wake;
pub mod words;

pub use account::{Account, AccountView, CallState, CallingView, FriendView, RingView};
pub use identity::Identity;
pub use link::{Asked, Joining, LinkCode, Linking};
pub use list::{Device, DeviceId, DeviceList, PersonId};
pub use wake::{Address, Push, Rung, read_ring};
pub use words::RecoveryWords;
