//! What one device keeps: its own key, and the list it is on.

use crate::list::{Device, DeviceId, DeviceList, PersonId};
use crate::words::RecoveryWords;
use anyhow::{Context, Result, ensure};
use iroh::SecretKey;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "identity.json";
const VERSION: u32 = 1;

/// This device, as one of somebody's. Every change is saved before it returns.
#[derive(Debug)]
pub struct Identity {
    path: PathBuf,
    key: SecretKey,
    list: DeviceList,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    key: SecretKey,
    list: DeviceList,
}

impl Identity {
    /// The identity kept in `dir`, or `None` if there isn't one yet. One that
    /// can't be read is an error, never `None`: it must not be replaced.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let path = dir.join(FILE);
        let reading = || format!("can't read your identity at {}", path.display());
        let json = match fs::read(&path) {
            Ok(json) => json,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(reading),
        };
        let Version { version } = serde_json::from_slice(&json).with_context(reading)?;
        ensure!(
            version == VERSION,
            "your identity was saved by a newer Spacetime: update this one"
        );
        let Saved { key, list, .. } = serde_json::from_slice(&json).with_context(reading)?;
        Ok(Some(Self { path, key, list }))
    }

    /// Become someone new. Show the words once; they aren't kept anywhere.
    pub fn create(dir: &Path, device_name: &str) -> Result<(Self, RecoveryWords)> {
        ensure_free(dir)?;
        let words = RecoveryWords::generate()?;
        Ok((Self::start(dir, &words, device_name, None)?, words))
    }

    /// Become the person `words` belong to, with this as their only device.
    ///
    /// If this device already is that person's, what it knows of their list makes
    /// sure the new one beats it.
    pub fn recover(dir: &Path, words: &RecoveryWords, device_name: &str) -> Result<Self> {
        let known = Self::load(dir)?;
        if let Some(known) = &known {
            ensure!(
                known.person() == words.person(),
                "those words belong to someone other than who this device is"
            );
        }
        Self::start(dir, words, device_name, known.map(|k| k.list).as_ref())
    }

    fn start(
        dir: &Path,
        words: &RecoveryWords,
        name: &str,
        earlier: Option<&DeviceList>,
    ) -> Result<Self> {
        let key = SecretKey::generate();
        let list = DeviceList::start(&words.master_key(), key.public(), name, earlier);
        Self::save_new(dir, key, list)
    }

    /// Become one of the devices on `list`, which another device just added.
    pub(crate) fn join(dir: &Path, key: SecretKey, list: DeviceList) -> Result<Self> {
        ensure_joinable(dir, list.person())?;
        ensure!(list.contains(key.public()), "this device wasn't added");
        Self::save_new(dir, key, list)
    }

    fn save_new(dir: &Path, key: SecretKey, list: DeviceList) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let path = dir.join(FILE);
        save(&path, &key, &list)?;
        Ok(Self { path, key, list })
    }

    pub fn person(&self) -> PersonId {
        self.list.person()
    }

    pub(crate) fn key(&self) -> &SecretKey {
        &self.key
    }

    /// This device.
    pub fn device(&self) -> DeviceId {
        self.key.public()
    }

    pub fn list(&self) -> &DeviceList {
        &self.list
    }

    pub fn devices(&self) -> Vec<Device> {
        self.list.devices()
    }

    /// False once another of the person's devices has removed this one.
    pub fn is_current(&self) -> bool {
        self.list.contains(self.device())
    }

    pub fn remove(&mut self, device: DeviceId) -> Result<()> {
        self.edit(|key, list| list.remove(key, device))
    }

    pub(crate) fn add(&mut self, device: DeviceId, name: &str) -> Result<()> {
        self.edit(|key, list| list.add(key, device, name))
    }

    /// Take in another copy of the list. True if it said anything new.
    pub fn merge(&mut self, other: &DeviceList) -> Result<bool> {
        self.edit(|_, list| list.merge(other))
    }

    /// Change the list and save it, or do neither.
    fn edit<T>(&mut self, f: impl FnOnce(&SecretKey, &mut DeviceList) -> Result<T>) -> Result<T> {
        let mut list = self.list.clone();
        // Another window may have saved something since, such as a removal.
        let dir = self.path.parent().context("it isn't in a folder")?;
        if let Ok(Some(saved)) = Self::load(dir)
            && saved.device() == self.device()
        {
            list.merge(&saved.list)?;
        }
        let out = f(&self.key, &mut list)?;
        if list != self.list {
            save(&self.path, &self.key, &list)?;
            self.list = list;
        }
        Ok(out)
    }
}

/// Whether this device can be linked to `person`: if it's nobody's, or was theirs
/// already. Then it may have missed that they recovered, and still think it is.
pub(crate) fn ensure_joinable(dir: &Path, person: PersonId) -> Result<()> {
    match Identity::load(dir)? {
        Some(known) if known.person() == person => Ok(()),
        _ => ensure_free(dir),
    }
}

/// A device can start afresh once another has removed it.
pub(crate) fn ensure_free(dir: &Path) -> Result<()> {
    ensure!(
        Identity::load(dir)?.is_none_or(|i| !i.is_current()),
        "this device already has an identity"
    );
    Ok(())
}

/// Replace the file in one step, so a crash leaves the old one or the new one.
fn save(path: &Path, key: &SecretKey, list: &DeviceList) -> Result<()> {
    let json = serde_json::to_vec_pretty(&Saved {
        version: VERSION,
        key: key.clone(),
        list: list.clone(),
    })?;
    write_private(path, &json)
        .with_context(|| format!("can't save your identity at {}", path.display()))
}

/// Replace a file that only this user can read, in one step.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = path.with_extension("new");
    // Left by a crash, perhaps with other permissions.
    match fs::remove_file(&new) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = private(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&new, path)?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// A new file that only this user can read. On Windows, a user's own folders
/// already see to that.
fn private(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_is_kept_and_its_words_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("identity");
        assert!(Identity::load(&home).unwrap().is_none());
        let (made, words) = Identity::create(&home, "laptop").unwrap();
        assert!(made.person() == words.person());

        let kept = Identity::load(&home).unwrap().unwrap();
        assert_eq!((kept.device(), kept.list()), (made.device(), made.list()));
        assert!(kept.is_current());
        assert!(Identity::create(&home, "again").is_err());

        let file = fs::read_to_string(home.join(FILE)).unwrap();
        let master = words.master_key().to_bytes();
        let hex: String = master.iter().map(|b| format!("{b:02x}")).collect();
        assert!(!file.contains(&hex) && !file.contains(&format!("{:?}", master)));
        let all: Vec<_> = words.words().collect();
        assert!(!all.iter().all(|w| file.contains(w)));
        assert_eq!(fs::read_dir(&home).unwrap().count(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(home.join(FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_damaged_or_newer_identity_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "{", r#"{"version":2}"#, r#"{"version":1}"#] {
            fs::write(dir.path().join(FILE), bad).unwrap();
            assert!(Identity::load(dir.path()).is_err());
            assert!(Identity::create(dir.path(), "x").is_err());
            assert_eq!(fs::read_to_string(dir.path().join(FILE)).unwrap(), bad);
        }
    }

    #[test]
    fn two_windows_do_not_undo_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let (mut one, _) = Identity::create(dir.path(), "laptop").unwrap();
        let (phone, tablet) = (SecretKey::generate(), SecretKey::generate());
        one.add(phone.public(), "phone").unwrap();
        let mut two = Identity::load(dir.path()).unwrap().unwrap();
        one.remove(phone.public()).unwrap();
        two.add(tablet.public(), "tablet").unwrap();
        assert!(!two.list().contains(phone.public()));
        let kept = Identity::load(dir.path()).unwrap().unwrap();
        assert_eq!(kept.list(), two.list());
    }

    #[test]
    fn words_bring_back_the_person_on_a_new_device_or_a_robbed_one() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut laptop, words) = Identity::create(old.path(), "laptop").unwrap();
        let thief = SecretKey::generate();
        laptop.add(thief.public(), "phone").unwrap();
        let mut list = laptop.list().clone();
        list.remove(&thief, laptop.device()).unwrap();
        assert!(laptop.merge(&list).unwrap());
        assert!(!laptop.is_current());
        assert!(laptop.remove(thief.public()).is_err());

        let back = Identity::recover(old.path(), &words, "laptop").unwrap();
        assert!(back.is_current() && back.person() == laptop.person());
        assert!(!back.list().contains(thief.public()));
        list.merge(back.list()).unwrap();
        assert_eq!(&list, back.list());

        let elsewhere = Identity::recover(new.path(), &words, "phone").unwrap();
        assert!(elsewhere.person() == laptop.person());
        let others = RecoveryWords::generate().unwrap();
        assert!(Identity::recover(new.path(), &others, "phone").is_err());
    }
}
