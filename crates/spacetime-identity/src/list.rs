//! The device list: "these devices are me", signed.
//!
//! The master key signs a [`Start`] naming the first device. After that, devices
//! sign [`Change`]s that add or remove one. A list is the start and every change
//! since, so anyone can check it without asking anybody, and two copies combine
//! into the same list whichever way round they meet.
//!
//! **Removals win.** A removal counts if whoever signed it was *ever* on the list,
//! even if they have been removed too, as nothing proves which came first. So a
//! thief can remove your devices, and the recovery code makes a new start that
//! beats every earlier one.
//!
//! **A removed device can't add more.** It could sign an addition and date it
//! before its removal. So a removal names the devices its target had added
//! ([`What::Removed::keeping`]), and any other it claims to have added is void.

use anyhow::{Context, Result, bail, ensure};
use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::clean_name;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

const START: &[u8] = b"spacetime/identity/start/1\0";
const CHANGE: &[u8] = b"spacetime/identity/change/1\0";

/// Nobody has this many. It bounds what a stranger can make us store and check.
const MAX_DEVICES: usize = 32;
const MAX_CHANGES: usize = 256;

/// The public half of a master key: who someone is, for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonId(pub(crate) PublicKey);

impl fmt::Display for PersonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The public half of the key that one device made for itself.
pub type DeviceId = PublicKey;

type Hash = [u8; 32];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Start {
    person: PersonId,
    /// When it was signed, in milliseconds. The latest start is the one that counts.
    at: u64,
    device: DeviceId,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Change {
    /// The start this follows, so that it means nothing after a recovery.
    start: Hash,
    by: DeviceId,
    /// In milliseconds. Only for showing: nothing depends on it being true.
    at: u64,
    what: What,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum What {
    Added {
        device: DeviceId,
        name: String,
    },
    Removed {
        device: DeviceId,
        /// Those it had added that still count.
        keeping: BTreeSet<DeviceId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Signed<T> {
    body: T,
    signature: Signature,
}

impl<T: Serialize> Signed<T> {
    fn new(context: &[u8], body: T, key: &SecretKey) -> Self {
        let signature = key.sign(&bytes(context, &body));
        Self { body, signature }
    }

    fn verify(&self, context: &[u8], by: &PublicKey) -> Result<()> {
        by.verify(&bytes(context, &self.body), &self.signature)
            .ok()
            .context("a signature in the device list is wrong")
    }

    fn hash(&self, context: &[u8]) -> Hash {
        blake3::hash(&bytes(context, &self.body)).into()
    }
}

/// What gets signed. `context` keeps one kind from passing for another.
fn bytes(context: &[u8], body: &impl Serialize) -> Vec<u8> {
    postcard::to_extend(body, context.to_vec()).expect("plain data can be written")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    /// When it was added, by the clock of whichever device added it.
    pub added_at: SystemTime,
}

/// Always a list that checks out: reading one that doesn't is an error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct DeviceList {
    start: Signed<Start>,
    changes: BTreeMap<Hash, Signed<Change>>,
}

/// A list as it is stored and sent.
#[derive(Serialize, Deserialize)]
struct Written {
    start: Signed<Start>,
    changes: Vec<Signed<Change>>,
}

impl From<DeviceList> for Written {
    fn from(list: DeviceList) -> Self {
        Self {
            start: list.start,
            changes: list.changes.into_values().collect(),
        }
    }
}

impl TryFrom<Written> for DeviceList {
    type Error = anyhow::Error;

    fn try_from(written: Written) -> Result<Self> {
        ensure!(written.changes.len() <= MAX_CHANGES, "too many changes");
        let start = written.start;
        start.verify(START, &start.body.person.0)?;
        ensure!(is_clean(&start.body.name), "a device name can't be shown");
        let hash = start.hash(START);
        let mut changes = BTreeMap::new();
        for change in written.changes {
            ensure!(change.body.start == hash, "a change to some other list");
            change.verify(CHANGE, &change.body.by)?;
            match &change.body.what {
                What::Added { name, .. } => {
                    ensure!(is_clean(name), "a device name can't be shown");
                }
                What::Removed { keeping, .. } => {
                    ensure!(keeping.len() <= MAX_DEVICES, "too many devices");
                }
            }
            changes.insert(change.hash(CHANGE), change);
        }
        let list = Self { start, changes };
        let ever = list.reach(|_, _| true);
        for change in list.changes.values() {
            ensure!(
                ever.contains(&change.body.by),
                "a change by a device that was never on the list"
            );
            if let What::Removed { device, .. } = &change.body.what {
                ensure!(ever.contains(device), "it removes an unknown device");
            }
        }
        Ok(list)
    }
}

impl DeviceList {
    /// A new list, which beats `earlier` and any older one.
    pub(crate) fn start(
        master: &SecretKey,
        device: DeviceId,
        name: &str,
        earlier: Option<&Self>,
    ) -> Self {
        let at = now().max(earlier.map_or(0, |e| e.start.body.at.saturating_add(1)));
        let body = Start {
            person: PersonId(master.public()),
            at,
            device,
            name: device_name(name),
        };
        Self {
            start: Signed::new(START, body, master),
            changes: BTreeMap::new(),
        }
    }

    pub fn person(&self) -> PersonId {
        self.start.body.person
    }

    /// The devices on it now, oldest first.
    pub fn devices(&self) -> Vec<Device> {
        let mut found = BTreeMap::new();
        let mut see = |id: DeviceId, at: u64, name: &str| {
            // Added twice over, the first one names it.
            let new = (at, name.to_string());
            let known = found.entry(id).or_insert_with(|| new.clone());
            *known = new.min(known.clone());
        };
        let start = &self.start.body;
        see(start.device, start.at, &start.name);
        for (_, at, device, name) in self.added() {
            see(device, at, name);
        }
        let current = self.current();
        let mut devices: Vec<Device> = found
            .into_iter()
            .filter(|(id, _)| current.contains(id))
            .map(|(id, (at, name))| Device {
                id,
                name,
                added_at: UNIX_EPOCH
                    .checked_add(std::time::Duration::from_millis(at))
                    .unwrap_or(UNIX_EPOCH),
            })
            .collect();
        devices.sort_by_key(|d| (d.added_at, d.id));
        devices
    }

    pub fn contains(&self, device: DeviceId) -> bool {
        self.current().contains(&device)
    }

    /// Who added whom, when, and as what.
    fn added(&self) -> impl Iterator<Item = (DeviceId, u64, DeviceId, &str)> {
        self.changes.values().filter_map(|c| match &c.body.what {
            What::Added { device, name } => Some((c.body.by, c.body.at, *device, name.as_str())),
            What::Removed { .. } => None,
        })
    }

    fn removed(&self) -> impl Iterator<Item = (DeviceId, &BTreeSet<DeviceId>)> {
        self.changes.values().filter_map(|c| match &c.body.what {
            What::Removed { device, keeping } => Some((*device, keeping)),
            What::Added { .. } => None,
        })
    }

    /// Every device that leads back to the first one through additions `counts`
    /// accepts, given who added whom.
    fn reach(&self, counts: impl Fn(DeviceId, DeviceId) -> bool) -> BTreeSet<DeviceId> {
        let mut children: BTreeMap<DeviceId, Vec<DeviceId>> = BTreeMap::new();
        for (by, _, device, _) in self.added() {
            children.entry(by).or_default().push(device);
        }
        let first = self.start.body.device;
        let mut reached = BTreeSet::from([first]);
        let mut next = vec![first];
        while let Some(by) = next.pop() {
            for &device in children.get(&by).into_iter().flatten() {
                if counts(by, device) && reached.insert(device) {
                    next.push(device);
                }
            }
        }
        reached
    }

    /// Devices whose addition counts, including those removed since.
    fn valid(&self) -> BTreeSet<DeviceId> {
        self.reach(|by, device| {
            self.removed()
                .all(|(gone, keeping)| gone != by || keeping.contains(&device))
        })
    }

    fn current(&self) -> BTreeSet<DeviceId> {
        let mut devices = self.valid();
        for (gone, _) in self.removed() {
            devices.remove(&gone);
        }
        devices
    }

    pub(crate) fn add(&mut self, by: &SecretKey, device: DeviceId, name: &str) -> Result<()> {
        ensure!(
            !self.reach(|_, _| true).contains(&device),
            "that device has been on your list before, and needs a new key"
        );
        ensure!(
            self.current().len() < MAX_DEVICES,
            "you can have {MAX_DEVICES} devices"
        );
        let name = device_name(name);
        self.change(by, What::Added { device, name })
    }

    pub(crate) fn remove(&mut self, by: &SecretKey, device: DeviceId) -> Result<()> {
        ensure!(self.contains(device), "that device isn't on your list");
        ensure!(
            device != by.public(),
            "a device can't remove itself: use another, or your recovery code"
        );
        // Not only those still on the list: others may have been added by one
        // that isn't.
        let valid = self.valid();
        let keeping = self
            .added()
            .filter(|(adder, _, added, _)| *adder == device && valid.contains(added))
            .map(|(_, _, added, _)| added)
            .collect();
        self.change(by, What::Removed { device, keeping })
    }

    fn change(&mut self, by: &SecretKey, what: What) -> Result<()> {
        ensure!(
            self.contains(by.public()),
            "this device is no longer on your list"
        );
        if let What::Removed { keeping, .. } = &what {
            ensure!(keeping.len() <= MAX_DEVICES, FULL);
        }
        ensure!(self.changes.len() < MAX_CHANGES, FULL);
        let body = Change {
            start: self.start.hash(START),
            by: by.public(),
            at: now(),
            what,
        };
        let change = Signed::new(CHANGE, body, by);
        self.changes.insert(change.hash(CHANGE), change);
        Ok(())
    }

    /// Only where it starts, which is enough to show that it beats an older list.
    pub(crate) fn only_start(&self) -> Self {
        Self {
            start: self.start.clone(),
            changes: BTreeMap::new(),
        }
    }

    /// As much of this as `device` should be told, which has shown it is that
    /// device: all of it if it's on it. If it was removed, only what proves so, as
    /// it may be a thief's by now. Strangers are told nothing.
    pub(crate) fn for_device(&self, device: DeviceId) -> Option<Self> {
        if self.contains(device) {
            return Some(self.clone());
        }
        if !self.reach(|_, _| true).contains(&device) {
            return None;
        }
        let mut told = self.only_start();
        // Whoever removed it, and everyone who leads to them and to it.
        let mut wanted = BTreeSet::from([device]);
        for (hash, change) in &self.changes {
            if matches!(&change.body.what, What::Removed { device: gone, .. } if *gone == device) {
                wanted.insert(change.body.by);
                told.changes.insert(*hash, change.clone());
            }
        }
        let mut next: Vec<_> = wanted.iter().copied().collect();
        while let Some(id) = next.pop() {
            for (hash, change) in &self.changes {
                if matches!(&change.body.what, What::Added { device, .. } if *device == id) {
                    told.changes.insert(*hash, change.clone());
                    if wanted.insert(change.body.by) {
                        next.push(change.body.by);
                    }
                }
            }
        }
        Some(told)
    }

    /// Whether this came of a later recovery than `other`.
    pub(crate) fn supersedes(&self, other: &Self) -> bool {
        self.person() == other.person() && self.rank() > other.rank()
    }

    /// The highest is the one that counts.
    fn rank(&self) -> (u64, Hash) {
        (self.start.body.at, self.start.hash(START))
    }

    /// Take in what another copy knows. True if this one changed.
    pub fn merge(&mut self, other: &Self) -> Result<bool> {
        ensure!(
            self.person() == other.person(),
            "that device list is someone else's"
        );
        match self.rank().cmp(&other.rank()) {
            Ordering::Greater => Ok(false),
            Ordering::Less => {
                *self = other.clone();
                Ok(true)
            }
            Ordering::Equal => {
                let new: Vec<_> = other
                    .changes
                    .iter()
                    .filter(|(hash, _)| !self.changes.contains_key(*hash))
                    .collect();
                if self.changes.len() + new.len() > MAX_CHANGES {
                    bail!(FULL);
                }
                let changed = !new.is_empty();
                self.changes
                    .extend(new.into_iter().map(|(h, c)| (*h, c.clone())));
                Ok(changed)
            }
        }
    }
}

const FULL: &str = "your device list is full: your recovery code can start a new one";

fn is_clean(name: &str) -> bool {
    !name.is_empty() && clean_name(name) == name
}

/// A name for a device, made fit to show.
pub(crate) fn device_name(name: &str) -> String {
    let name = clean_name(name.trim());
    if name.is_empty() {
        "Unnamed device".into()
    } else {
        name
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SecretKey {
        SecretKey::generate()
    }

    /// A master key, a first device, and their list.
    fn person() -> (SecretKey, SecretKey, DeviceList) {
        let (master, first) = (key(), key());
        let list = DeviceList::start(&master, first.public(), "laptop", None);
        (master, first, list)
    }

    fn on(list: &DeviceList, keys: &[&SecretKey]) -> bool {
        list.current() == keys.iter().map(|k| k.public()).collect()
    }

    /// Both ways round, which must agree.
    fn merged(a: &DeviceList, b: &DeviceList) -> DeviceList {
        let (mut ab, mut ba) = (a.clone(), b.clone());
        ab.merge(b).unwrap();
        ba.merge(a).unwrap();
        assert_eq!(ab, ba);
        ab
    }

    fn rewritten(list: &DeviceList, edit: impl Fn(&mut Written)) -> Result<DeviceList> {
        let mut written = Written::from(list.clone());
        edit(&mut written);
        DeviceList::try_from(written)
    }

    #[test]
    fn devices_add_and_remove_each_other() {
        let (_, laptop, mut list) = person();
        let (phone, tablet) = (key(), key());
        list.add(&laptop, phone.public(), "phone").unwrap();
        list.add(&phone, tablet.public(), " tab\u{7}let ").unwrap();
        let names: BTreeSet<_> = list.devices().into_iter().map(|d| d.name).collect();
        assert_eq!(
            names,
            ["laptop", "phone", "tablet"].map(String::from).into()
        );

        // What the phone added stays when the phone goes, and when more go.
        list.remove(&tablet, phone.public()).unwrap();
        assert!(on(&list, &[&laptop, &tablet]));
        list.remove(&tablet, laptop.public()).unwrap();
        assert!(on(&list, &[&tablet]));

        let err = list.add(&phone, key().public(), "x").unwrap_err();
        assert!(err.to_string().contains("no longer"));
        assert!(list.add(&tablet, phone.public(), "phone").is_err());
        assert!(list.remove(&tablet, tablet.public()).is_err());
        assert!(list.add(&key(), key().public(), "x").is_err());

        let json = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<DeviceList>(&json).unwrap(), list);
    }

    #[test]
    fn at_the_same_moment_additions_combine_and_removals_win() {
        let (_, laptop, mut list) = person();
        let (phone, tablet, desktop) = (key(), key(), key());
        list.add(&laptop, phone.public(), "phone").unwrap();
        let (mut on_laptop, mut on_phone) = (list.clone(), list);
        on_laptop.add(&laptop, tablet.public(), "tablet").unwrap();
        on_phone.add(&phone, desktop.public(), "desktop").unwrap();
        let both = merged(&on_laptop, &on_phone);
        assert!(on(&both, &[&laptop, &phone, &tablet, &desktop]));

        let (mut a, mut b) = (both.clone(), both);
        a.remove(&laptop, phone.public()).unwrap();
        b.remove(&phone, laptop.public()).unwrap();
        assert!(on(&merged(&a, &b), &[&tablet, &desktop]));
        assert!(!a.clone().merge(&a).unwrap(), "nothing new");
    }

    #[test]
    fn a_stolen_device_cannot_add_more_once_removed() {
        let (_, laptop, mut list) = person();
        let (phone, tablet, planted, more) = (key(), key(), key(), key());
        list.add(&laptop, phone.public(), "phone").unwrap();
        list.add(&phone, tablet.public(), "tablet").unwrap();
        // The thief keeps a copy from before the phone was removed.
        let mut thiefs = list.clone();
        list.remove(&laptop, phone.public()).unwrap();
        thiefs.add(&phone, planted.public(), "planted").unwrap();
        thiefs.add(&planted, more.public(), "more").unwrap();
        assert!(on(&merged(&list, &thiefs), &[&laptop, &tablet]));
    }

    #[test]
    fn the_recovery_code_beats_a_thief() {
        let (master, laptop, mut list) = person();
        let phone = key();
        list.add(&laptop, phone.public(), "phone").unwrap();
        list.remove(&phone, laptop.public()).unwrap();
        assert!(on(&list, &[&phone]));

        let new = key();
        let fresh = DeviceList::start(&master, new.public(), "new", Some(&list));
        assert!(on(&merged(&list, &fresh), &[&new]));
        // What the thief signs afterwards still follows the old start.
        list.add(&phone, key().public(), "x").unwrap();
        assert!(on(&merged(&list, &fresh), &[&new]));
        // Even if the last start came from a clock running fast.
        let mut ahead = fresh.clone();
        ahead.start.body.at += 1_000_000_000;
        ahead.start = Signed::new(START, ahead.start.body.clone(), &master);
        let newest = DeviceList::start(&master, new.public(), "new", Some(&ahead));
        assert_eq!(merged(&ahead, &newest), newest);
    }

    #[test]
    fn a_forged_list_is_refused() {
        let (_, laptop, mut list) = person();
        let phone = key();
        list.add(&laptop, phone.public(), "phone").unwrap();
        assert!(rewritten(&list, |_| {}).is_ok());

        let stranger = key();
        // Somebody else's start under this person's name.
        assert!(
            rewritten(&list, |w| {
                w.changes.clear();
                w.start.body.device = stranger.public();
                w.start = Signed::new(START, w.start.body.clone(), &stranger);
            })
            .is_err()
        );
        // A stranger adding themself, properly signed.
        assert!(
            rewritten(&list, |w| {
                let mut body = w.changes[0].body.clone();
                body.by = stranger.public();
                w.changes.push(Signed::new(CHANGE, body, &stranger));
            })
            .is_err()
        );
        // A device's name, start or signer changed after signing.
        assert!(
            rewritten(&list, |w| {
                if let What::Added { name, .. } = &mut w.changes[0].body.what {
                    *name = "other".into();
                }
            })
            .is_err()
        );
        assert!(rewritten(&list, |w| w.changes[0].body.start = [0; 32]).is_err());
        assert!(rewritten(&list, |w| w.changes[0].body.by = phone.public()).is_err());
        // Names that could mislead, even properly signed.
        assert!(
            rewritten(&list, |w| {
                let mut body = w.changes[0].body.clone();
                body.what = What::Added {
                    device: phone.public(),
                    name: "a\nb".into(),
                };
                w.changes[0] = Signed::new(CHANGE, body, &laptop);
            })
            .is_err()
        );

        let (_, _, other) = person();
        assert!(list.merge(&other).is_err());
    }

    #[test]
    fn a_removed_device_is_told_so_and_no_more() {
        let (master, laptop, mut list) = person();
        let (phone, tablet, desktop) = (key(), key(), key());
        list.add(&laptop, phone.public(), "phone").unwrap();
        let phones = list.clone();
        list.add(&laptop, tablet.public(), "tablet").unwrap();
        list.add(&tablet, desktop.public(), "desktop").unwrap();
        assert_eq!(list.for_device(phone.public()).unwrap(), list);
        assert!(list.for_device(key().public()).is_none());
        list.remove(&tablet, phone.public()).unwrap();

        let told = list.for_device(phone.public()).unwrap();
        // It checks out on its own.
        assert_eq!(rewritten(&told, |_| {}).unwrap(), told);
        assert!(!merged(&phones, &told).contains(phone.public()));
        let json = serde_json::to_string(&told).unwrap();
        assert!(!json.contains("desktop"));

        let fresh = DeviceList::start(&master, key().public(), "new", Some(&list));
        assert!(fresh.supersedes(&list) && !list.supersedes(&fresh));
        assert!(!merged(&phones, &fresh.only_start()).contains(phone.public()));
    }

    #[test]
    fn a_list_has_limits() {
        let (_, laptop, mut list) = person();
        for _ in 1..MAX_DEVICES {
            list.add(&laptop, key().public(), "x").unwrap();
        }
        assert!(list.add(&laptop, key().public(), "x").is_err());
        assert!(
            rewritten(&list, |w| {
                let one = w.changes[0].clone();
                w.changes.resize(MAX_CHANGES + 1, one);
            })
            .is_err()
        );
    }
}
