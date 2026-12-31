//! Proving who we are when knocking on a friend's session, and to nobody else.
//!
//! A session has a key of its own, so whoever knocks can't tell whose it is, and
//! mustn't say who they are to a stranger. What they send instead is one mark for
//! each device of each friend. Only the two devices a mark is between can make it
//! or recognize it, and to anyone else it's noise. They're padded with noise too,
//! so that how many there are says little about how many friends someone has.
//!
//! A mark holds for one guest on one session, and the connection proves both of
//! those, so a host who is knocked on can't pass it off as their own elsewhere.

use crate::friends::Friends;
use crate::link::hash;
use crate::list::{DeviceId, DeviceList, PersonId};
use anyhow::{Result, anyhow};
use data_encoding::BASE64URL_NOPAD;
use iroh::{EndpointId, SecretKey};
use std::collections::HashSet;

const MARK: usize = 16;
/// There is always a multiple of this many.
const ROUND: usize = 256;
/// As many as fit in a greeting.
const MOST: usize = 4 * ROUND;

type Mark = [u8; MARK];

/// The guest who knocks, and the session they knock on.
#[derive(Clone, Copy)]
pub(crate) struct Visit {
    pub host: EndpointId,
    pub guest: EndpointId,
}

/// `who` knocks, and `key` and `other` are the two devices it's between, either
/// way round. `None` if `other` isn't a sound key.
fn mark(key: &SecretKey, other: DeviceId, who: PersonId, visit: Visit) -> Option<Mark> {
    let ours = key.as_signing_key().to_scalar_bytes();
    let point = other.as_verifying_key().to_montgomery();
    let shared = point.mul_clamped(ours).to_bytes();
    // Some keys make this the same with everyone's, and so no secret.
    if shared == [0; 32] {
        return None;
    }
    let all = hash(
        "spacetime 2026-12 knock v1",
        &[
            &shared,
            who.0.as_bytes(),
            visit.host.as_bytes(),
            visit.guest.as_bytes(),
        ],
    );
    all[..MARK].try_into().ok()
}

/// What to send with a knock by `me`, or with `None`, by nobody in particular.
/// Should there be too many friends, those `first` come first.
pub(crate) fn prove(
    me: Option<(&SecretKey, &DeviceList, &Friends)>,
    first: impl Fn(DeviceId) -> bool,
    visit: Visit,
) -> Result<String> {
    let mut marks: Vec<Mark> = Vec::new();
    if let Some((key, list, friends)) = me
        && list.contains(key.public())
    {
        let devices = friends.iter().flat_map(|f| f.list.devices());
        let mut devices: Vec<_> = devices.map(|d| d.id).collect();
        devices.sort_by_key(|id| !first(*id));
        devices.truncate(MOST);
        marks.extend(
            devices
                .into_iter()
                .filter_map(|d| mark(key, d, list.person(), visit)),
        );
    }
    let mut noise = vec![0; marks.len().max(1).next_multiple_of(ROUND) * MARK];
    getrandom::fill(&mut noise).map_err(|e| anyhow!("no randomness: {e}"))?;
    let (noise, _) = noise.as_chunks::<MARK>();
    marks.extend(&noise[marks.len()..]);
    // Each is as good as random, so this leaves nothing of the order they were in.
    marks.sort_unstable();
    Ok(BASE64URL_NOPAD.encode(marks.as_flattened()))
}

/// Which friend sent `proof` with their knock, if any did.
pub(crate) fn recognize(
    key: &SecretKey,
    friends: &Friends,
    visit: Visit,
    proof: &str,
) -> Option<PersonId> {
    let proof = BASE64URL_NOPAD.decode(proof.as_bytes()).ok()?;
    let (marks, _) = proof.as_chunks::<MARK>();
    let marks: HashSet<&Mark> = marks.iter().take(MOST).collect();
    let theirs = |person: PersonId, list: &DeviceList| {
        let mut devices = list.devices().into_iter();
        devices.any(|d| mark(key, d.id, person, visit).is_some_and(|m| marks.contains(&m)))
    };
    let friend = friends.iter().find(|f| theirs(f.person(), &f.list))?;
    Some(friend.person())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friends::{Friend, Named};
    use crate::identity::Identity;
    use tempfile::{TempDir, tempdir};

    struct Someone {
        me: Identity,
        friends: Friends,
        _dir: TempDir,
    }

    impl Someone {
        fn new() -> Self {
            let dir = tempdir().unwrap();
            let (me, _) = Identity::create(dir.path(), "laptop").unwrap();
            let friends = Friends::load(dir.path(), me.person()).unwrap();
            Self {
                me,
                friends,
                _dir: dir,
            }
        }

        fn knows(&mut self, list: &DeviceList) {
            let friend = Friend::new(Named::new("a friend"), list.clone());
            self.friends.add(friend).unwrap();
        }

        fn prove(&self, visit: Visit) -> String {
            let me = (self.me.key(), self.me.list(), &self.friends);
            prove(Some(me), |_| false, visit).unwrap()
        }

        fn recognize(&self, visit: Visit, proof: &str) -> Option<PersonId> {
            recognize(self.me.key(), &self.friends, visit, proof)
        }
    }

    fn visit() -> Visit {
        let [host, guest] = [0; 2].map(|_| SecretKey::generate().public());
        Visit { host, guest }
    }

    fn friends() -> (Someone, Someone) {
        let (mut hana, mut priya) = (Someone::new(), Someone::new());
        hana.knows(priya.me.list());
        priya.knows(hana.me.list());
        (hana, priya)
    }

    #[test]
    fn a_friend_is_recognized_and_a_stranger_is_not() {
        let (hana, priya) = friends();
        let mut stranger = Someone::new();
        // Being a friend takes both.
        stranger.knows(hana.me.list());
        let visit = visit();
        let proof = priya.prove(visit);
        let person = hana.recognize(visit, &proof).unwrap();
        assert!(person == priya.me.person());
        assert!(hana.recognize(visit, &stranger.prove(visit)).is_none());
        // Nor can a stranger who hosts tell who it was.
        assert!(stranger.recognize(visit, &proof).is_none());
        for wrong in ["", "?", "AAAA", &proof[..20]] {
            assert!(hana.recognize(visit, wrong).is_none());
        }
    }

    #[test]
    fn a_proof_is_of_no_use_to_whoever_was_given_it() {
        let (hana, priya) = friends();
        let mut mallory = Someone::new();
        mallory.knows(hana.me.list());
        // Priya knocks on Mallory's session, who tries it on Hana's.
        let (at_mallorys, at_hanas) = (visit(), visit());
        let proof = priya.prove(at_mallorys);
        assert!(hana.recognize(at_hanas, &proof).is_none());
        let same_guest = Visit {
            guest: at_mallorys.guest,
            ..at_hanas
        };
        assert!(hana.recognize(same_guest, &proof).is_none());
        let same_host = Visit {
            host: at_mallorys.host,
            ..at_hanas
        };
        assert!(hana.recognize(same_host, &proof).is_none());
    }

    #[test]
    fn a_friend_cannot_pass_another_off_as_themself() {
        let (mut hana, priya) = friends();
        let mut mallory = Someone::new();
        mallory.me.add(priya.me.device(), "not mine").unwrap();
        hana.knows(mallory.me.list());
        let visit = visit();
        let person = hana.recognize(visit, &priya.prove(visit)).unwrap();
        assert!(person == priya.me.person());
    }

    #[test]
    fn removed_friends_and_devices_are_strangers() {
        let (mut hana, mut priya) = friends();
        let visit = visit();
        let phone = SecretKey::generate();
        priya.me.add(phone.public(), "phone").unwrap();
        let from_phone = || {
            let me = (&phone, priya.me.list(), &priya.friends);
            prove(Some(me), |_| false, visit).unwrap()
        };
        let proof = from_phone();
        assert!(hana.recognize(visit, &proof).is_none());
        hana.knows(priya.me.list());
        assert!(hana.recognize(visit, &proof).is_some());

        priya.me.remove(phone.public()).unwrap();
        hana.knows(priya.me.list());
        assert!(hana.recognize(visit, &proof).is_none());

        let proof = priya.prove(visit);
        assert!(hana.recognize(visit, &proof).is_some());
        hana.friends.remove(priya.me.person()).unwrap();
        assert!(hana.recognize(visit, &proof).is_none());
    }

    #[test]
    fn its_length_gives_nothing_away() {
        let (hana, priya) = friends();
        let visit = visit();
        let nobody = prove(None, |_| false, visit).unwrap();
        assert_eq!(nobody.len(), priya.prove(visit).len());
        assert!(hana.recognize(visit, &nobody).is_none());
    }

    #[test]
    fn with_too_many_friends_those_online_come_first() {
        let (hana, mut priya) = friends();
        for _ in 0..450 {
            let [master, laptop, phone, tablet] = [0; 4].map(|_| SecretKey::generate());
            let mut list = DeviceList::start(&master, laptop.public(), "laptop", None);
            for other in [phone, tablet] {
                list.add(&laptop, other.public(), "another").unwrap();
            }
            priya.knows(&list);
        }
        let visit = visit();
        let me = (priya.me.key(), priya.me.list(), &priya.friends);
        let proof = prove(Some(me), |id| id == hana.me.device(), visit).unwrap();
        assert!(hana.recognize(visit, &proof).is_some());
        // With the rest of a greeting, it has to fit in 32 KB.
        assert!(proof.len() < 24 * 1024, "{}", proof.len());
    }
}
