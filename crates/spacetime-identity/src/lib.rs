//! One person, on however many devices they have. See `docs/identity.md`.
//!
//! - [`words`]: twelve words that are the master key. Shown once, never kept.
//! - [`list`]: the signed note that says "these devices are me".
//! - [`identity`]: what one device keeps, and what it can do with it.
//! - [`link`]: making another device yours.
//! - [`sync`]: telling each other about changes to the list.
//! - [`qr`]: link codes as pictures.
//! - [`account`]: all of it, as something for an interface to show.

pub mod account;
pub mod identity;
pub mod link;
pub mod list;
pub mod qr;
pub mod sync;
pub mod words;

pub use account::{Account, AccountView};
pub use identity::Identity;
pub use link::{Asked, Joining, LinkCode, Linking};
pub use list::{Device, DeviceId, DeviceList, PersonId};
pub use words::RecoveryWords;
