//! Ringing a phone on which Spacetime isn't open.
//!
//! Only Google and Apple can wake one, at an address they give the app. Each
//! phone tells friends its address, along with a key to seal rings with, so
//! that whoever passes a ring on can't tell who is calling. The ring itself
//! carries no way into the session: once awake, the phone connects to the
//! caller as ever, and hears the rest from them.

use crate::friends::Friends;
use crate::identity::Identity;
use crate::link::hash;
use crate::list::{DeviceId, now};
use anyhow::{Context, Result, anyhow, ensure};
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use data_encoding::BASE64URL_NOPAD;
use iroh::{SecretKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Longer than either gives out.
const MAX_ADDRESS: usize = 2048;
const NONCE: usize = 24;
/// Clocks differ, in milliseconds. A ring is held for less time than this.
const RECENT: u64 = 5 * 60 * 1000;

/// Who can wake a phone, and the address they know it by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "by", content = "token", rename_all = "snake_case")]
pub enum Address {
    Google(String),
    Apple(String),
}

impl Address {
    fn is_sound(&self) -> bool {
        let (Self::Google(token) | Self::Apple(token)) = self;
        (1..=MAX_ADDRESS).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
    }
}

/// How to wake one device.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Wake {
    // First, so that the latest is the greatest.
    at: u64,
    key: [u8; 32],
    /// `None` once it can't be.
    pub address: Option<Address>,
}

impl std::fmt::Debug for Wake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wake({})", self.at)
    }
}

impl Wake {
    /// `before` is what it replaces, perhaps from a clock that ran fast.
    pub fn new(address: Option<Address>, before: Option<&Self>) -> Result<Self> {
        ensure!(
            address.as_ref().is_none_or(Address::is_sound),
            "that isn't an address to wake a phone at"
        );
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("no randomness: {e}"))?;
        let at = now().max(before.map_or(0, |b| b.at.saturating_add(1)));
        Ok(Self { at, key, address })
    }
}

/// How to wake each of someone's devices.
pub(crate) type Wakes = BTreeMap<DeviceId, Wake>;

/// Take in `theirs`, for devices that `may` have one.
pub(crate) fn merge(ours: &mut Wakes, theirs: &Wakes, may: impl Fn(DeviceId) -> bool) {
    for (id, wake) in theirs {
        if !may(*id) || !wake.address.as_ref().is_none_or(Address::is_sound) {
            continue;
        }
        let known = ours.entry(*id).or_insert_with(|| wake.clone());
        if wake > known {
            *known = wake.clone();
        }
    }
}

/// Something to be passed on to a phone by whoever can wake it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Push {
    pub to: Address,
    /// Sealed, and always as long.
    pub ring: String,
}

fn signed(to: DeviceId, call: &[u8; 32], at: u64, stop: bool) -> [u8; 32] {
    hash(
        "spacetime 2026-12 ring v1",
        &[to.as_bytes(), call, &at.to_be_bytes(), &[stop.into()]],
    )
}

/// Ring the device `to`, or stop.
pub(crate) fn seal(
    key: &SecretKey,
    to: DeviceId,
    wake: &Wake,
    call: &str,
    stop: bool,
) -> Result<Option<Push>> {
    let Some(address) = &wake.address else {
        return Ok(None);
    };
    let call = *call.parse::<DeviceId>().context("not a call")?.as_bytes();
    let at = now();
    // Always as long, so that its length says nothing.
    let mut plain = Vec::new();
    plain.extend(key.public().as_bytes());
    plain.extend(call);
    plain.extend(at.to_be_bytes());
    plain.push(stop.into());
    plain.extend(key.sign(&signed(to, &call, at, stop)).to_bytes());
    let mut sealed = vec![0; NONCE];
    getrandom::fill(&mut sealed).map_err(|e| anyhow!("no randomness: {e}"))?;
    let nonce = XNonce::clone_from_slice(&sealed);
    let cipher = XChaCha20Poly1305::new((&wake.key).into());
    let body = cipher.encrypt(&nonce, &plain[..]);
    sealed.extend(body.map_err(|_| anyhow!("couldn't seal a ring"))?);
    Ok(Some(Push {
        to: address.clone(),
        ring: BASE64URL_NOPAD.encode(&sealed),
    }))
}

/// A friend is calling this phone, or has stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rung {
    pub call: String,
    /// Who it is, as we know them.
    pub name: String,
    pub stop: bool,
}

/// Read what woke this phone, from what's kept in `dir`. Needs nothing to be
/// running.
pub fn read_ring(dir: &Path, sealed: &str) -> Result<Rung> {
    let me = Identity::load(dir)?.context("this device isn't anybody's yet")?;
    ensure!(me.is_current(), "this device is no longer on your list");
    let friends = Friends::load(dir, me.person())?;
    let wake = friends.wakes.get(&me.device());
    let wake = wake.context("nobody was told how to wake this device")?;

    let sealed = BASE64URL_NOPAD.decode(sealed.as_bytes())?;
    let (nonce, body) = sealed.split_at_checked(NONCE).context("cut short")?;
    let cipher = XChaCha20Poly1305::new((&wake.key).into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), body);
    let plain = plain.map_err(|_| anyhow!("not sealed for this phone"))?;
    ensure!(plain.len() == 32 + 32 + 8 + 1 + 64, "not a ring");
    let (from, rest) = plain.split_at(32);
    let (call, rest) = rest.split_at(32);
    let (at, rest) = rest.split_at(8);
    let (stop, signature) = rest.split_at(1);
    let from = DeviceId::from_bytes(from.try_into()?)?;
    let call: [u8; 32] = call.try_into()?;
    let (at, stop) = (u64::from_be_bytes(at.try_into()?), stop[0] != 0);
    // All friends have the key, so who it is takes a signature.
    let signature = Signature::from_bytes(signature.try_into()?);
    from.verify(&signed(me.device(), &call, at, stop), &signature)
        .map_err(|_| anyhow!("not signed by who it says"))?;
    ensure!(now().abs_diff(at) < RECENT, "it's too late, or a repeat");
    let friend = friends.iter().find(|f| f.list.contains(from));
    let friend = friend.context("not from a friend")?;
    Ok(Rung {
        call: DeviceId::from_bytes(&call)?.to_string(),
        name: friend.named.shown(),
        stop,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friends::{Friend, Named};
    use tempfile::{TempDir, tempdir};

    fn someone(name: &str) -> (TempDir, Identity, Friends) {
        let dir = tempdir().unwrap();
        let (me, _) = Identity::create(dir.path(), "phone").unwrap();
        let mut friends = Friends::load(dir.path(), me.person()).unwrap();
        friends.me = Named::new(name);
        let address = Some(Address::Google(format!("{name}-token")));
        let wake = Wake::new(address, None).unwrap();
        friends.wakes.insert(me.device(), wake);
        friends.save(dir.path()).unwrap();
        (dir, me, friends)
    }

    fn knows(dir: &Path, friends: &mut Friends, them: &Identity, name: &str) {
        let friend = Friend::new(Named::new(name), them.list().clone());
        friends.add(friend).unwrap();
        friends.save(dir).unwrap();
    }

    #[test]
    fn only_friends_can_ring_and_nobody_else_can_read_it() {
        let (dir, zach, mut friends) = someone("Zach");
        let ((ben_dir, ben, _), (_c, stranger, _)) = (someone("Ben"), someone("Cy"));
        knows(dir.path(), &mut friends, &ben, "Ben");
        let wake = friends.wakes[&zach.device()].clone();
        let call = SecretKey::generate().public().to_string();
        let ring = |key: &SecretKey, stop| {
            let push = seal(key, zach.device(), &wake, &call, stop);
            push.unwrap().unwrap()
        };

        let push = ring(ben.key(), false);
        assert_eq!(push.to, Address::Google("Zach-token".into()));
        let rung = read_ring(dir.path(), &push.ring).unwrap();
        assert_eq!(
            (rung.call.as_str(), rung.name.as_str()),
            (call.as_str(), "Ben")
        );
        assert!(!rung.stop);
        let stop = ring(ben.key(), true);
        assert!(read_ring(dir.path(), &stop.ring).unwrap().stop);
        assert_eq!(push.ring.len(), stop.ring.len());
        assert_ne!(push.ring, ring(ben.key(), false).ring);

        // Someone else with the key, another phone, and a changed one.
        assert!(read_ring(dir.path(), &ring(stranger.key(), false).ring).is_err());
        assert!(read_ring(ben_dir.path(), &push.ring).is_err());
        assert!(read_ring(dir.path(), &push.ring[..40]).is_err());
        assert!(read_ring(dir.path(), "").is_err());

        friends.remove(ben.person()).unwrap();
        friends.save(dir.path()).unwrap();
        assert!(read_ring(dir.path(), &push.ring).is_err());
    }

    #[test]
    fn the_latest_address_counts_and_only_for_known_devices() {
        let [phone, other] = [0; 2].map(|_| SecretKey::generate().public());
        let old = Wake::new(Some(Address::Google("old".into())), None).unwrap();
        let new = Wake::new(Some(Address::Google("new".into())), Some(&old)).unwrap();
        let mut ours = Wakes::from([(phone, new.clone())]);
        let theirs = Wakes::from([(phone, old), (other, new.clone())]);
        merge(&mut ours, &theirs, |id| id == phone);
        assert_eq!(ours, Wakes::from([(phone, new.clone())]));
        assert!(Wake::new(Some(Address::Apple("a b".into())), None).is_err());
        assert!(Wake::new(Some(Address::Apple(String::new())), None).is_err());
        let gone = Wake::new(None, Some(&new)).unwrap();
        merge(&mut ours, &Wakes::from([(phone, gone)]), |_| true);
        assert_eq!(ours[&phone].address, None);
    }
}
