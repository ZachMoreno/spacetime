//! Someone's friends, as each of their devices keeps them.
//!
//! Every part says when it last changed, so two copies combine into the same one
//! whichever way round they meet. Only a person's own devices share these.

use crate::handle::Handles;
use crate::identity::write_private;
use crate::list::{DeviceId, DeviceList, PersonId, now};
use crate::wake::{self, Wakes};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::clean_name;
use std::io::ErrorKind;
use std::path::Path;

const FILE: &str = "friends.json";
const VERSION: u32 = 1;
const MAX_FRIENDS: usize = 500;

/// What someone calls themself, and when they decided on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Named {
    // First, so that the latest is the greatest.
    at: u64,
    name: String,
}

impl Named {
    pub fn new(name: &str) -> Self {
        Self {
            at: now(),
            name: name.trim().into(),
        }
    }

    /// Safe to show, whoever chose it.
    pub fn shown(&self) -> String {
        clean_name(&self.name)
    }
}

/// Whether someone may be on their friends' Top 8s, where those friends' friends
/// see their name, and when they decided that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Listed {
    // First, so that the latest is the greatest.
    at: u64,
    pub yes: bool,
}

impl Default for Listed {
    fn default() -> Self {
        Self { at: 0, yes: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Friend {
    pub named: Named,
    /// Who they are, and how to tell their devices.
    pub list: DeviceList,
    /// How to ring those that aren't open.
    pub wakes: Wakes,
    /// `None` until a version that can ask them has said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Listed>,
    /// When they were added or removed, whichever was last.
    at: u64,
    /// Kept, so that a device that missed it doesn't bring them back.
    gone: bool,
}

impl Friend {
    pub fn new(named: Named, list: DeviceList) -> Self {
        Self {
            named,
            list,
            wakes: Wakes::new(),
            listed: None,
            at: now(),
            gone: false,
        }
    }

    pub fn person(&self) -> PersonId {
        self.list.person()
    }

    fn merge(&mut self, other: &Self) -> Result<()> {
        self.list.merge(&other.list)?;
        let list = &self.list;
        wake::merge(&mut self.wakes, &other.wakes, |id| list.contains(id));
        self.named = self.named.clone().max(other.named.clone());
        self.listed = self.listed.max(other.listed);
        (self.at, self.gone) = (self.at, self.gone).max((other.at, other.gone));
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Friends {
    version: u32,
    /// Whose these are.
    person: PersonId,
    pub me: Named,
    #[serde(default)]
    pub listed: Listed,
    /// How friends can ring our own.
    pub wakes: Wakes,
    #[serde(default)]
    pub handles: Handles,
    /// By person, and including those that are gone.
    all: Vec<Friend>,
}

impl Friends {
    /// Those kept in `dir`, if they're `person`'s.
    pub fn load(dir: &Path, person: PersonId) -> Result<Self> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let none = Self {
            version: VERSION,
            person,
            me: Named::default(),
            listed: Listed::default(),
            wakes: Wakes::new(),
            handles: Handles::default(),
            all: Vec::new(),
        };
        let path = dir.join(FILE);
        let reading = || format!("can't read your friends at {}", path.display());
        let json = match std::fs::read(&path) {
            Ok(json) => json,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(none),
            Err(e) => return Err(e).with_context(reading),
        };
        let Version { version } = serde_json::from_slice(&json).with_context(reading)?;
        ensure!(
            version == VERSION,
            "your friends were saved by a newer Spacetime: update this one"
        );
        let kept: Self = serde_json::from_slice(&json).with_context(reading)?;
        Ok(if kept.person == person { kept } else { none })
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join(FILE);
        write_private(&path, &serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("can't save your friends at {}", path.display()))
    }

    pub fn person(&self) -> PersonId {
        self.person
    }

    /// Only those who still are.
    pub fn iter(&self) -> impl Iterator<Item = &Friend> {
        self.all.iter().filter(|f| !f.gone)
    }

    pub fn get(&self, person: PersonId) -> Option<&Friend> {
        self.iter().find(|f| f.person() == person)
    }

    pub fn add(&mut self, friend: Friend) -> Result<()> {
        ensure!(friend.person() != self.person, "that's you");
        match self
            .all
            .binary_search_by_key(&friend.person(), Friend::person)
        {
            Ok(i) => {
                let known = &mut self.all[i];
                // Even if they were removed by a clock that runs fast.
                let at = friend.at.max(known.at.saturating_add(1));
                known.merge(&friend)?;
                (known.at, known.gone) = (at, false);
            }
            Err(i) => {
                ensure!(
                    self.all.len() < MAX_FRIENDS,
                    "you can have {MAX_FRIENDS} friends"
                );
                self.all.insert(i, friend);
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, person: PersonId) -> Result<()> {
        let mut all = self.all.iter_mut();
        let friend = all.find(|f| f.person() == person && !f.gone);
        let friend = friend.context("they aren't your friend")?;
        (friend.at, friend.gone) = (now().max(friend.at.saturating_add(1)), true);
        Ok(())
    }

    /// Take in what another of the same person's devices has.
    pub fn merge(&mut self, other: &Self) -> Result<()> {
        ensure!(
            self.person == other.person,
            "those are someone else's friends"
        );
        self.me = self.me.clone().max(other.me.clone());
        self.listed = self.listed.max(other.listed);
        wake::merge(&mut self.wakes, &other.wakes, |_| true);
        self.handles.merge(&other.handles);
        for theirs in &other.all {
            if theirs.person() == self.person {
                continue;
            }
            match self
                .all
                .binary_search_by_key(&theirs.person(), Friend::person)
            {
                Ok(i) => self.all[i].merge(theirs)?,
                Err(i) if self.all.len() < MAX_FRIENDS => self.all.insert(i, theirs.clone()),
                Err(_) => log::warn!("too many friends to keep"),
            }
        }
        Ok(())
    }

    /// Whether this person may be on their friends' Top 8s.
    pub fn set_listed(&mut self, yes: bool) {
        if self.listed.yes != yes {
            let at = now().max(self.listed.at.saturating_add(1));
            self.listed = Listed { at, yes };
        }
    }

    /// What `person` says about being on ours.
    pub fn heard_listed(&mut self, person: PersonId, listed: Option<Listed>) {
        if let Some(friend) = self.all.iter_mut().find(|f| f.person() == person) {
            friend.listed = friend.listed.max(listed);
        }
    }

    /// Take in what a friend says of themself, on a device that has shown it is
    /// `from`. Returns who they are, or `None` if that isn't a friend's device.
    pub fn heard(
        &mut self,
        from: DeviceId,
        named: &Named,
        list: &DeviceList,
        wakes: &Wakes,
    ) -> Option<PersonId> {
        let person = list.person();
        let known = self
            .all
            .iter_mut()
            .find(|f| f.person() == person && !f.gone)?;
        let mut combined = known.list.clone();
        combined.merge(list).ok()?;
        // Whether this device was removed is for the others to say, so it can't
        // get back on by leaving that out, nor get on without one that's on.
        if !combined.contains(from) {
            return None;
        }
        wake::merge(&mut known.wakes, wakes, |id| combined.contains(id));
        known.list = combined;
        known.named = known.named.clone().max(named.clone());
        Some(person)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    /// Someone, and the key of their only device.
    fn someone(name: &str) -> (Friend, SecretKey) {
        let (master, key) = (SecretKey::generate(), SecretKey::generate());
        let list = DeviceList::start(&master, key.public(), "laptop", None);
        (Friend::new(Named::new(name), list), key)
    }

    fn mine() -> Friends {
        let dir = tempfile::tempdir().unwrap();
        Friends::load(dir.path(), someone("me").0.person()).unwrap()
    }

    fn names(friends: &Friends) -> Vec<String> {
        let mut names: Vec<_> = friends.iter().map(|f| f.named.shown()).collect();
        names.sort();
        names
    }

    #[test]
    fn two_devices_end_up_with_the_same_friends() {
        let (ana, ben) = (someone("Ana").0, someone("Ben").0);
        let mut laptop = mine();
        laptop.add(ana.clone()).unwrap();
        let mut phone = laptop.clone();
        phone.add(ben.clone()).unwrap();
        laptop.remove(ana.person()).unwrap();
        laptop.me = Named::new("Zach");
        laptop.set_listed(false);
        phone.heard_listed(ben.person(), Some(Listed { at: 2, yes: false }));
        phone.heard_listed(ben.person(), Some(Listed { at: 1, yes: true }));
        phone.heard_listed(ben.person(), None);
        let (mut a, mut b) = (laptop.clone(), phone.clone());
        a.merge(&phone).unwrap();
        b.merge(&laptop).unwrap();
        assert_eq!(a, b);
        assert_eq!(names(&a), ["Ben"]);
        assert_eq!(a.me.shown(), "Zach");
        assert!(!b.listed.yes && !a.get(ben.person()).unwrap().listed.unwrap().yes);

        // And friends again, after all.
        b.add(ana).unwrap();
        a.merge(&b).unwrap();
        assert_eq!(names(&a), ["Ana", "Ben"]);
        assert!(a.merge(&mine()).is_err());
    }

    #[test]
    fn friends_are_kept_for_whoever_they_belong_to() {
        let dir = tempfile::tempdir().unwrap();
        let mut friends = mine();
        friends.add(someone("Ana").0).unwrap();
        friends.save(dir.path()).unwrap();
        assert_eq!(Friends::load(dir.path(), friends.person).unwrap(), friends);
        assert_eq!(
            names(&Friends::load(dir.path(), mine().person).unwrap()).len(),
            0
        );
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert!(Friends::load(dir.path(), friends.person).is_err());
    }

    #[test]
    fn only_a_friends_own_devices_speak_for_them() {
        let (ana, laptop) = someone("Ana");
        let (phone, planted) = (SecretKey::generate(), SecretKey::generate());
        let mut friends = mine();
        friends.add(ana.clone()).unwrap();
        // A device we hadn't heard of, on a list that shows it's hers.
        let mut list = ana.list.clone();
        list.add(&laptop, phone.public(), "phone").unwrap();
        let renamed = Named::new("Ana B");
        assert!(
            friends
                .heard(planted.public(), &renamed, &list, &Wakes::new())
                .is_none()
        );
        assert_eq!(names(&friends), ["Ana"]);
        assert!(
            friends.heard(phone.public(), &renamed, &list, &Wakes::new()) == Some(ana.person())
        );
        assert_eq!(names(&friends), ["Ana B"]);

        // Once we know it was removed, it can't pretend otherwise.
        let stolen = list.clone();
        list.remove(&laptop, phone.public()).unwrap();
        assert!(
            friends
                .heard(laptop.public(), &renamed, &list, &Wakes::new())
                .is_some()
        );
        assert!(
            friends
                .heard(phone.public(), &renamed, &stolen, &Wakes::new())
                .is_none()
        );

        let (stranger, key) = someone("Ana");
        assert!(
            friends
                .heard(key.public(), &renamed, &stranger.list, &Wakes::new())
                .is_none()
        );
        friends.remove(ana.person()).unwrap();
        assert!(
            friends
                .heard(laptop.public(), &renamed, &list, &Wakes::new())
                .is_none()
        );
    }
}
