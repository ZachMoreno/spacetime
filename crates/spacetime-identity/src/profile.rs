//! Someone's page: what it says, and how it looks.
//!
//! Ours is two files, which are the user's to change with anything they like, and
//! every copy says when it was last changed, so that the latest wins on all of
//! their devices. Friends' come straight from one of theirs, over the connection
//! [`online`](crate::online) keeps, and are kept to look at while they're away.

use crate::friends::{Friend, Friends};
use crate::identity::write_private;
use crate::link::hash;
use crate::list::{PersonId, now};
use anyhow::{Context, Result, ensure};
use data_encoding::{BASE64, HEXLOWER};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::clean_name;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Apart from the rest, as it's for the user to open.
const OWN: &str = "page";
const FACTS: &str = "profile.json";
const PAGE: &str = "profile.html";
/// Of friends' pages, and what there is of each.
const FOLDER: &str = "profiles";
const INDEX: &str = "index.json";
const VERSION: u32 = 1;

const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_PICTURE: usize = 512 * 1024;
const MAX_STATUS: usize = 200;
const MAX_ABOUT: usize = 2000;
const MAX_LINKS: usize = 20;
const MAX_LABEL: usize = 80;
const MAX_URL: usize = 2000;
const MAX_TOP: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Friends,
    /// Only the person's own devices.
    Me,
}

impl Audience {
    fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// All but the name, which friends already know.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub shown_to: Audience,
    pub status: String,
    pub about: String,
    pub links: Vec<Link>,
    /// As a `data:` URL, or empty.
    pub picture: String,
    /// Friends, in the order they're shown. Never sent to any of them: what they
    /// see of it is made of [`Place`]s.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<PersonId>,
    #[serde(skip_serializing_if = "Audience::is_usual")]
    pub top_shown_to: Audience,
    /// The HTML, or empty for the one that comes with the app.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Profile({:?})", self.status)
    }
}

impl Profile {
    /// Whether it's something to keep, whoever it came from.
    fn check(&self) -> Result<()> {
        let short = |what: &str, text: &str, most: usize| {
            let long = text.chars().count() > most;
            ensure!(!long, "{what} can be at most {most} characters");
            Ok(())
        };
        short("the status", &self.status, MAX_STATUS)?;
        short("the text about you", &self.about, MAX_ABOUT)?;
        ensure!(self.links.len() <= MAX_LINKS, "at most {MAX_LINKS} links");
        for link in &self.links {
            short("a link's name", &link.label, MAX_LABEL)?;
            short("a link", &link.url, MAX_URL)?;
            let web = ["https://", "http://"].iter().any(|s| {
                let start = link.url.get(..s.len());
                start.is_some_and(|start| start.eq_ignore_ascii_case(s))
            });
            ensure!(web, "a link has to start with https://");
        }
        ensure!(self.top.len() <= MAX_TOP, "a Top 8 has at most {MAX_TOP}");
        let twice = (self.top.iter().enumerate()).any(|(i, p)| self.top[..i].contains(p));
        ensure!(!twice, "someone is on your Top 8 twice");
        ensure!(self.page.len() <= MAX_PAGE, "the page can be at most 2 MB");
        self.check_picture()
    }

    fn check_picture(&self) -> Result<()> {
        if self.picture.is_empty() {
            return Ok(());
        }
        let picture = self.picture.strip_prefix("data:image/");
        let picture = picture.and_then(|p| p.split_once(";base64,"));
        let (kind, data) = picture.context("the picture has to be inside the file")?;
        ensure!(
            data.len() <= MAX_PICTURE.div_ceil(3) * 4,
            "the picture can be at most 512 KB"
        );
        let data = BASE64.decode(data.as_bytes());
        let data = data.context("the picture is damaged")?;
        // Not SVG, which can hold far more than a picture.
        let sound = match kind {
            "jpeg" => data.starts_with(&[0xff, 0xd8, 0xff]),
            "png" => data.starts_with(b"\x89PNG"),
            "webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
            _ => false,
        };
        ensure!(sound, "the picture has to be a JPEG, PNG or WebP");
        Ok(())
    }

    fn hash(&self) -> Result<String> {
        let all = hash(
            "spacetime 2026-12 profile v1",
            &[&serde_json::to_vec(self)?],
        );
        Ok(HEXLOWER.encode(&all[..16]))
    }
}

/// Someone on a Top 8, as its owner's friends hear of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Place {
    pub name: String,
    /// Tells whoever knows them too that it's them, and nobody else anything.
    pub who: String,
}

impl Place {
    /// `person`, on the Top 8 of `owner`.
    pub fn who(owner: PersonId, person: PersonId) -> String {
        let (owner, person) = (owner.0.as_bytes(), person.0.as_bytes());
        HEXLOWER.encode(&hash("spacetime 2027-01 top 8 v1", &[owner, person])[..16])
    }

    fn of(owner: PersonId, friend: &Friend) -> Self {
        Self {
            name: friend.named.shown(),
            who: Self::who(owner, friend.person()),
        }
    }
}

/// Someone on a friend's Top 8, as an interface shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Topped {
    pub name: String,
    /// A `data:` URL, or empty for someone this person doesn't know.
    pub picture: String,
    /// If they're a friend of this person's too, with a page to see.
    pub person: Option<String>,
}

/// A friend's page, as an interface shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub profile: Profile,
    pub top8: Vec<Topped>,
}

/// Which one of someone's profiles this is.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Stamp {
    // First, so that the latest is the greatest.
    at: u64,
    pub hash: String,
}

/// What a device says it has, for the other to ask for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Offered {
    pub stamp: Stamp,
    /// Whether friends may have it. If not, they let go of what they had.
    pub shown: bool,
}

/// One device's copy, on its way to another.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Edition {
    pub stamp: Stamp,
    pub profile: Option<Profile>,
}

#[derive(Serialize, Deserialize)]
struct Facts {
    version: u32,
    person: PersonId,
    /// What it was when the app last saved it. Whatever differs from that was
    /// changed since, in an editor.
    saved: Stamp,
    #[serde(flatten)]
    profile: Profile,
}

/// Something that changes whenever a file does.
type Seen = [Option<(SystemTime, u64)>; 2];

/// This person's own.
pub(crate) struct Mine {
    dir: PathBuf,
    person: PersonId,
    stamp: Stamp,
    profile: Profile,
    seen: Seen,
}

impl Mine {
    /// What's kept in `dir`, if it's `person`'s. If it can't be read, that's an
    /// error from [`refresh`](Self::refresh), and nothing is replaced until then.
    pub fn open(dir: &Path, person: PersonId) -> Self {
        let mut mine = Self {
            dir: dir.join(OWN),
            person,
            stamp: Stamp::default(),
            profile: Profile::default(),
            seen: Seen::default(),
        };
        if let Err(e) = mine.refresh() {
            log::warn!("{e:#}");
        }
        mine
    }

    pub fn person(&self) -> PersonId {
        self.person
    }

    pub fn folder(&self) -> &Path {
        &self.dir
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn offer(&self) -> Offered {
        Offered {
            stamp: self.stamp.clone(),
            shown: self.stamp != Stamp::default() && self.profile.shown_to == Audience::Friends,
        }
    }

    pub fn edition(&self) -> Edition {
        Edition {
            stamp: self.stamp.clone(),
            profile: Some(self.profile.clone()),
        }
    }

    /// What friends may have of it, if anything.
    pub fn for_friends(&self) -> Option<Edition> {
        let profile = Profile {
            top: Vec::new(),
            top_shown_to: Audience::default(),
            ..self.profile.clone()
        };
        self.offer().shown.then_some(Edition {
            stamp: self.stamp.clone(),
            profile: Some(profile),
        })
    }

    /// The Top 8 that friends may see: only those who still are, and have said
    /// that they may be on it.
    pub fn top(&self, friends: &Friends) -> Vec<Place> {
        if !self.offer().shown || self.profile.top_shown_to != Audience::Friends {
            return Vec::new();
        }
        let all = self.profile.top.iter().filter_map(|p| friends.get(*p));
        all.filter(|f| f.listed.is_some_and(|l| l.yes))
            .map(|f| Place::of(self.person, f))
            .collect()
    }

    fn look(&self) -> Seen {
        [FACTS, PAGE].map(|file| {
            let about = fs::metadata(self.dir.join(file)).ok()?;
            Some((about.modified().ok()?, about.len()))
        })
    }

    /// Take in what was changed in an editor, or by another window.
    pub fn refresh(&mut self) -> Result<()> {
        let seen = self.look();
        if seen == self.seen {
            return Ok(());
        }
        let path = self.dir.join(FACTS);
        let reading = || format!("can't read your page at {}", path.display());
        let facts = match read(&path).with_context(reading)? {
            Some(json) => {
                let facts: Facts = serde_json::from_slice(&json).with_context(reading)?;
                ensure!(
                    facts.version == VERSION,
                    "your page was saved by a newer Spacetime: update this one"
                );
                Some(facts)
            }
            None => None,
        };
        let Some(mut facts) = facts.filter(|f| f.person == self.person) else {
            self.seen = seen;
            return Ok(());
        };
        let page = read(&self.dir.join(PAGE)).with_context(reading)?;
        let page = String::from_utf8(page.unwrap_or_default());
        facts.profile.page = page.context("your page isn't text")?;
        facts.profile.check().with_context(reading)?;
        let hash = facts.profile.hash()?;
        if hash != facts.saved.hash {
            let at = now().max(facts.saved.at.max(self.stamp.at).saturating_add(1));
            return self.write(Stamp { at, hash }, facts.profile);
        }
        if facts.saved > self.stamp {
            (self.stamp, self.profile) = (facts.saved, facts.profile);
        }
        self.seen = seen;
        Ok(())
    }

    /// Change it, unless there is something here that can't be read.
    pub fn save(&mut self, profile: Profile) -> Result<()> {
        self.refresh()?;
        profile.check()?;
        let hash = profile.hash()?;
        if hash == self.stamp.hash {
            return Ok(());
        }
        let at = now().max(self.stamp.at.saturating_add(1));
        self.write(Stamp { at, hash }, profile)
    }

    /// Take in the copy on another of this person's devices.
    pub fn merge(&mut self, theirs: Edition) -> Result<()> {
        self.refresh()?;
        let Some(profile) = theirs.profile.filter(|_| theirs.stamp > self.stamp) else {
            return Ok(());
        };
        profile.check()?;
        ensure!(profile.hash()? == theirs.stamp.hash, "it was changed");
        self.write(theirs.stamp, profile)
    }

    fn write(&mut self, stamp: Stamp, profile: Profile) -> Result<()> {
        let saving = || format!("can't save your page in {}", self.dir.display());
        fs::create_dir_all(&self.dir).with_context(saving)?;
        let page = self.dir.join(PAGE);
        // Should this stop halfway, it looks as if it was changed in an editor.
        if profile.page.is_empty() {
            remove(&page).with_context(saving)?;
        } else if read(&page).ok().flatten().as_deref() != Some(profile.page.as_bytes()) {
            write_private(&page, profile.page.as_bytes()).with_context(saving)?;
        }
        let facts = Facts {
            version: VERSION,
            person: self.person,
            saved: stamp.clone(),
            profile: Profile {
                page: String::new(),
                ..profile.clone()
            },
        };
        let json = serde_json::to_vec_pretty(&facts)?;
        write_private(&self.dir.join(FACTS), &json).with_context(saving)?;
        (self.stamp, self.profile) = (stamp, profile);
        self.seen = self.look();
        Ok(())
    }
}

/// What a friend has shown.
#[derive(Default, Serialize, Deserialize)]
struct Heard {
    /// The page that's kept, or that there is none to see, and since when.
    page: Offered,
    top: Vec<Place>,
    /// Which page they had when they last said who is on it.
    at: Stamp,
}

/// Friends' pages, as last seen.
pub(crate) struct Theirs {
    dir: PathBuf,
    index: BTreeMap<PersonId, Heard>,
}

impl Theirs {
    pub fn open(dir: &Path) -> Self {
        let dir = dir.join(FOLDER);
        let index = read(&dir.join(INDEX)).ok().flatten();
        // They can all be asked for again.
        let index: Option<Vec<_>> = index.and_then(|json| serde_json::from_slice(&json).ok());
        let index = index.unwrap_or_default().into_iter().collect();
        Self { dir, index }
    }

    fn path(&self, person: PersonId) -> PathBuf {
        self.dir.join(format!("{person}.json"))
    }

    /// Something that changes with what there is to see of `person`.
    pub fn version(&self, person: PersonId) -> Option<String> {
        let heard = self.index.get(&person).filter(|h| h.page.shown)?;
        let mut version = heard.page.stamp.hash.clone();
        for place in &heard.top {
            version += &format!(" {} {}", place.who, place.name);
        }
        Some(version)
    }

    /// Take in who is on `person`'s Top 8. Whether that changed anything.
    pub fn hear(&mut self, person: PersonId, offer: &Offered, top: &[Place]) -> Result<bool> {
        // Another of their devices may not know of their latest.
        if self.index.get(&person).is_some_and(|h| h.at > offer.stamp) {
            return Ok(false);
        }
        let sound = |p: &&Place| p.who.len() <= 64;
        let top = top.iter().filter(sound).take(MAX_TOP);
        let top = top.map(|p| Place {
            name: clean_name(&p.name),
            who: p.who.clone(),
        });
        let top: Vec<_> = top.collect();
        let known = self.index.get(&person);
        let (now, at) = known.map_or((&[][..], None), |h| (&h.top, Some(&h.at)));
        let changed = now != top;
        if changed || at.is_some_and(|at| *at != offer.stamp) {
            let heard = self.index.entry(person).or_default();
            (heard.top, heard.at) = (top, offer.stamp.clone());
            self.save()?;
        }
        Ok(changed)
    }

    pub fn top(&self, person: PersonId) -> &[Place] {
        self.index.get(&person).map_or(&[], |h| &h.top)
    }

    /// Only the picture on someone's page, or nothing.
    pub fn picture(&self, person: PersonId) -> String {
        self.get(person).map(|p| p.picture).unwrap_or_default()
    }

    /// Whether to ask for what `person` offers.
    pub fn wants(&self, person: PersonId, offer: &Offered) -> bool {
        let known = self.index.get(&person);
        known.is_none_or(|k| offer.stamp > k.page.stamp) && *offer != Offered::default()
    }

    pub fn get(&self, person: PersonId) -> Result<Profile> {
        ensure!(self.version(person).is_some(), "they have no page to see");
        let json = read(&self.path(person))?.context("their page is gone")?;
        Ok(serde_json::from_slice(&json)?)
    }

    /// Keep what `person` sent, or with no profile, that they show none.
    pub fn keep(&mut self, person: PersonId, copy: Edition) -> Result<()> {
        let offer = Offered {
            stamp: copy.stamp,
            shown: copy.profile.is_some(),
        };
        if !self.wants(person, &offer) {
            return Ok(());
        }
        match &copy.profile {
            Some(profile) => {
                profile.check()?;
                fs::create_dir_all(&self.dir)?;
                write_private(&self.path(person), &serde_json::to_vec(profile)?)?;
            }
            None => remove(&self.path(person))?,
        }
        self.index.entry(person).or_default().page = offer;
        self.save()
    }

    /// Let go of anyone who isn't a friend any more.
    pub fn only(&mut self, friends: &Friends) -> Result<()> {
        let gone = |p: &&PersonId| friends.get(**p).is_none();
        let gone: Vec<_> = self.index.keys().filter(gone).copied().collect();
        if gone.is_empty() {
            return Ok(());
        }
        for person in gone {
            remove(&self.path(person))?;
            self.index.remove(&person);
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let index: Vec<_> = self.index.iter().collect();
        write_private(&self.dir.join(INDEX), &serde_json::to_vec(&index)?)?;
        Ok(())
    }
}

/// `None` if there is no such file.
fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;
    use tempfile::{TempDir, tempdir};

    fn person() -> PersonId {
        PersonId(SecretKey::generate().public())
    }

    fn says(status: &str) -> Profile {
        Profile {
            status: status.into(),
            ..Default::default()
        }
    }

    fn mine() -> (TempDir, Mine) {
        let dir = tempdir().unwrap();
        let mine = Mine::open(dir.path(), person());
        assert_eq!(mine.offer(), Offered::default());
        (dir, mine)
    }

    #[test]
    fn a_page_is_kept_and_can_be_changed_in_an_editor() {
        let (dir, mut mine) = mine();
        let mut profile = says("hello");
        profile.page = "<h1>{{name}}</h1>".into();
        mine.save(profile.clone()).unwrap();
        let first = mine.offer();
        assert!(first.shown);
        let again = Mine::open(dir.path(), mine.person);
        assert_eq!((again.offer(), again.profile()), (first.clone(), &profile));

        // While it's open, and while it isn't.
        fs::write(dir.path().join(OWN).join(PAGE), "<h1>{{name}}!</h1>").unwrap();
        mine.refresh().unwrap();
        assert_eq!(mine.profile().page, "<h1>{{name}}!</h1>");
        let second = mine.offer();
        assert!(second.stamp > first.stamp);
        let facts = fs::read_to_string(dir.path().join(OWN).join(FACTS)).unwrap();
        let facts = facts.replace("hello", "goodbye");
        fs::write(dir.path().join(OWN).join(FACTS), facts).unwrap();
        let mut again = Mine::open(dir.path(), mine.person);
        assert_eq!(again.profile().status, "goodbye");
        assert!(again.offer().stamp > second.stamp);
        let third = again.offer();
        again.refresh().unwrap();
        assert_eq!(Mine::open(dir.path(), mine.person).offer(), third);

        // Back to the one that comes with the app.
        again.save(says("goodbye")).unwrap();
        assert!(!dir.path().join(OWN).join(PAGE).exists());
        // It isn't anyone else's.
        assert_eq!(Mine::open(dir.path(), person()).offer(), Offered::default());
    }

    #[test]
    fn a_mistake_in_an_editor_is_pointed_out_and_never_overwritten() {
        let (dir, mut mine) = mine();
        mine.save(says("hello")).unwrap();
        let broken = "{ \"status\": \"half a th";
        fs::write(dir.path().join(OWN).join(FACTS), broken).unwrap();
        for _ in 0..2 {
            assert!(mine.refresh().is_err());
        }
        assert!(mine.save(says("other")).is_err());
        assert_eq!(mine.profile().status, "hello");
        let kept = fs::read_to_string(dir.path().join(OWN).join(FACTS)).unwrap();
        assert_eq!(kept, broken);
    }

    #[test]
    fn the_latest_wins_whichever_way_round_they_meet() {
        let ((_a, mut a), (_b, mut b)) = (mine(), mine());
        a.save(says("older")).unwrap();
        b.save(says("old")).unwrap();
        b.save(says("newer")).unwrap();
        b.stamp.at = a.stamp.at + 5;
        let (from_a, from_b) = (a.edition(), b.edition());
        a.merge(from_b.clone()).unwrap();
        b.merge(from_a).unwrap();
        assert_eq!((a.offer(), a.profile()), (b.offer(), b.profile()));
        assert_eq!(a.profile().status, "newer");
        // Even over a clock that runs fast.
        let mut ahead = says("from the future");
        ahead.about = "far".into();
        let stamp = Stamp {
            at: u64::MAX / 2,
            hash: ahead.hash().unwrap(),
        };
        a.merge(Edition {
            stamp,
            profile: Some(ahead),
        })
        .unwrap();
        let before = a.offer();
        a.save(says("now")).unwrap();
        assert!(a.offer().stamp > before.stamp);
    }

    #[test]
    fn only_what_a_page_can_hold_is_taken() {
        let ok = |change: &dyn Fn(&mut Profile)| {
            let mut profile = says("hi");
            change(&mut profile);
            profile.check().is_ok()
        };
        let link = |url: &str| {
            let url = url.to_string();
            move |p: &mut Profile| {
                p.links.push(Link {
                    label: "x".into(),
                    url: url.clone(),
                })
            }
        };
        assert!(ok(&link("https://example.com")) && ok(&link("HTTP://example.com")));
        for wrong in ["javascript:alert(1)", "file:///etc", "", "é", "example.com"] {
            assert!(!ok(&link(wrong)), "{wrong}");
        }
        let picture = |kind: &str, data: &[u8]| {
            let picture = format!("data:image/{kind};base64,{}", BASE64.encode(data));
            move |p: &mut Profile| p.picture = picture.clone()
        };
        assert!(ok(&picture("jpeg", &[0xff, 0xd8, 0xff, 0])));
        assert!(!ok(&picture("svg+xml", b"<svg>")) && !ok(&picture("png", b"<svg>")));
        assert!(!ok(&|p| p.picture = "https://example.com/x.png".into()));
        let mut big = vec![0; MAX_PICTURE + 3];
        big[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
        assert!(!ok(&picture("jpeg", &big)));
        assert!(!ok(&|p| p.page = " ".repeat(MAX_PAGE + 1)));
        assert!(!ok(&|p| p.status = "é".repeat(MAX_STATUS + 1)));
        assert!(ok(&|p| p.status = "é".repeat(MAX_STATUS)));
        let (ana, ben) = (person(), person());
        assert!(ok(&|p| p.top = vec![ana, ben]) && !ok(&|p| p.top = vec![ana, ben, ana]));
        assert!(!ok(&|p| p.top = (0..9).map(|_| person()).collect()));
    }

    #[test]
    fn what_a_friend_showed_goes_when_they_say_so_or_leave() {
        let dir = tempdir().unwrap();
        let ana = person();
        let copy = |at, profile: Option<Profile>| Edition {
            stamp: Stamp {
                at,
                hash: at.to_string(),
            },
            profile,
        };
        let mut theirs = Theirs::open(dir.path());
        assert!(!theirs.wants(ana, &Offered::default()));
        theirs.keep(ana, copy(2, Some(says("hi")))).unwrap();
        theirs.keep(ana, copy(1, Some(says("older")))).unwrap();
        let mut theirs = Theirs::open(dir.path());
        assert_eq!(theirs.get(ana).unwrap().status, "hi");
        assert_eq!(theirs.version(ana), Some("2".into()));

        theirs.keep(ana, copy(3, None)).unwrap();
        assert!(theirs.get(ana).is_err() && !theirs.path(ana).exists());
        // Another of their devices that hasn't heard changes nothing.
        theirs.keep(ana, copy(2, Some(says("hi")))).unwrap();
        assert_eq!(theirs.version(ana), None);

        theirs.keep(ana, copy(4, Some(says("back")))).unwrap();
        // Nobody can make a Top 8 of more, or of what isn't a name.
        let offer = |at| Offered {
            stamp: copy(at, None).stamp,
            shown: true,
        };
        let place = |name: &str| Place {
            name: name.into(),
            who: "x".into(),
        };
        let many = vec![place(&"é\n".repeat(500)); 20];
        assert!(theirs.hear(ana, &offer(4), &many).unwrap());
        assert!(!theirs.hear(ana, &offer(4), &many).unwrap());
        assert!(!theirs.hear(ana, &offer(3), &[]).unwrap());
        let kept = Theirs::open(dir.path());
        assert_eq!(kept.top(ana), vec![place(&"é".repeat(64)); MAX_TOP]);
        assert_ne!(kept.version(ana), Some("4".into()));
        let nobody = Friends::load(dir.path(), person()).unwrap();
        theirs.only(&nobody).unwrap();
        assert!(!theirs.path(ana).exists());
        assert!(Theirs::open(dir.path()).index.is_empty());
    }
}
