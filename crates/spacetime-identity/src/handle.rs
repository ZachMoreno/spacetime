//! Handles: a name that friends can be asked by, such as `@zach`.
//!
//! A directory passes requests on, and never says whether anyone has a handle. It
//! knows each by two keys made for it alone, which all of a person's devices have:
//! one signs what they ask of it, and it seals requests to the other. So it's told
//! who someone is only in a request, as it comes in. See `relay/directory.js`.
//!
//! ```text
//! asker → directory → handle   Asking   who I am, and where to leave an answer
//! handle → directory → asker   Yes      who I am, sealed so only the asker sees it
//! ```
//!
//! What the directory could do is give a handle to somebody else. Nothing here can
//! tell, so a code is still the way to be certain of who someone is.

use crate::account::Account;
use crate::befriend::Me;
use crate::friends::{Friend, Friends, Named};
use crate::link::hash;
use crate::list::{DeviceId, DeviceList, PersonId, now};
use crate::words::RecoveryWords;
use anyhow::{Context, Result, anyhow, bail, ensure};
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};
use curve25519_dalek::montgomery::MontgomeryPoint;
use data_encoding::BASE64URL_NOPAD as B64;
use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// As long as the directory keeps them, in milliseconds.
const KEPT: u64 = 30 * 24 * 60 * 60 * 1000;
/// Between looking for requests.
const EVERY: Duration = Duration::from_secs(15 * 60);
/// The same, when it couldn't be reached.
const AGAIN: Duration = Duration::from_secs(60);
const MAX_ASKS: usize = 50;
const OWNER: &str = "spacetime 2027-01 handle owner key v1";
/// What the directory takes.
const MAX_CARD: usize = 96 * 1024;

type Key = [u8; 32];

/// Sends JSON to the directory, and returns its answer and HTTP status.
pub type Directory = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<(u16, String)>> + Send>> + Send + Sync,
>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HandleView {
    pub name: String,
    /// The directory no longer takes this device's word for it.
    pub lost: bool,
    /// The recovery words would bring it back.
    pub recoverable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AskView {
    pub id: String,
    /// What they call themself.
    pub name: String,
}

/// What someone typed, as a handle.
pub(crate) fn parse(typed: &str) -> Result<String> {
    let name = typed.trim().trim_start_matches('@').to_ascii_lowercase();
    let fits = (3..=20).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && (name.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    ensure!(
        fits,
        "A handle is 3 to 20 letters, digits or underscores, and starts with a letter."
    );
    Ok(name)
}

fn random() -> Result<Key> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| anyhow!("no randomness: {e}"))?;
    Ok(key)
}

fn public(secret: &Key) -> Key {
    MontgomeryPoint::mul_base_clamped(*secret).to_bytes()
}

fn cipher(shared: Key, once: &[u8], to: &Key) -> ChaCha20Poly1305 {
    let secret = Sha256::new()
        .chain_update("spacetime sealed v1\n")
        .chain_update(shared)
        .chain_update(once)
        .chain_update(to);
    ChaCha20Poly1305::new(&secret.finalize())
}

/// Only whoever has the other half of `to` can open it.
fn seal(to: &Key, plain: &[u8]) -> Result<String> {
    let once = random()?;
    let shared = MontgomeryPoint(*to).mul_clamped(once).to_bytes();
    ensure!(shared != [0; 32], "that isn't a key");
    let mut sealed = public(&once).to_vec();
    // Each key is used for one message.
    let body = cipher(shared, &sealed, to).encrypt(&Nonce::default(), plain);
    sealed.extend(body.map_err(|_| anyhow!("couldn't seal it"))?);
    Ok(B64.encode(&sealed))
}

fn open(secret: &Key, sealed: &str) -> Result<Vec<u8>> {
    let sealed = B64.decode(sealed.as_bytes())?;
    let (once, body) = sealed.split_first_chunk::<32>().context("cut short")?;
    let shared = MontgomeryPoint(*once).mul_clamped(*secret).to_bytes();
    let plain = cipher(shared, once, &public(secret)).decrypt(&Nonce::default(), body);
    plain.map_err(|_| anyhow!("not sealed for us"))
}

/// Who someone is, on its way through the directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Card {
    named: Named,
    list: DeviceList,
    device: PublicKey,
    signature: Signature,
}

/// Ties a card to one request, so that it can't be used in another.
fn meaning(says: &str, name: &str, to: &Key, named: &Named) -> [u8; 32] {
    let named = serde_json::to_vec(named).expect("plain data can be written");
    hash(
        "spacetime 2027-01 handle card v1",
        &[says.as_bytes(), name.as_bytes(), to, &named],
    )
}

impl Card {
    fn new(me: Me, says: &str, name: &str, to: &Key) -> Self {
        Self {
            signature: me.key.sign(&meaning(says, name, to, &me.named)),
            device: me.key.public(),
            named: me.named,
            list: me.list,
        }
    }

    fn check(&self, says: &str, name: &str, to: &Key) -> Result<()> {
        let signed = meaning(says, name, to, &self.named);
        let signed = self.device.verify(&signed, &self.signature);
        ensure!(
            signed.is_ok() && self.list.contains(self.device),
            "they couldn't prove who they are"
        );
        ensure!(!self.named.shown().is_empty(), "they have no name");
        Ok(())
    }

    fn friend(self) -> Friend {
        Friend::new(self.named, self.list)
    }
}

const ASKS: &str = "asks";
const YES: &str = "yes";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Asking {
    card: Card,
    /// To seal the answer to. Where to leave it follows from this.
    to: Key,
}

/// Where the answer to whoever has `to` is left. Only the two of them can tell,
/// and the directory, which saw it on the way.
fn place(to: &Key) -> String {
    B64.encode(&hash("spacetime 2027-01 handle answer v1", &[to]))
}

/// Our own handle.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Mine {
    // First, so that the latest is the greatest.
    at: u64,
    /// `None` once it was given up.
    name: Option<String>,
    keys: Keys,
    /// Kept before the directory hears of them, as its answer may be lost.
    next: Option<Keys>,
    /// Every device that has had these keys.
    trusted: BTreeSet<DeviceId>,
    /// The recovery words can bring it back.
    recoverable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Keys {
    keeper: Key,
    inbox: Key,
}

impl Keys {
    fn new() -> Result<Self> {
        Ok(Self {
            keeper: random()?,
            inbox: random()?,
        })
    }

    fn signer(&self) -> SecretKey {
        SecretKey::from_bytes(&self.keeper)
    }

    fn keeper(&self) -> String {
        B64.encode(self.signer().public().as_bytes())
    }

    fn inbox(&self) -> String {
        B64.encode(&public(&self.inbox))
    }
}

/// How far a request to us has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    /// They're a friend now, but don't know it.
    Accepted,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Ask {
    at: u64,
    state: State,
    /// Until it's done.
    asking: Option<Asking>,
}

/// A request of ours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Asked {
    at: u64,
    name: String,
    secret: Key,
    /// Answered, or given up on.
    done: bool,
}

/// Signed with the recovery words, which aren't kept, for when there's a network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Recovery {
    at: u64,
    keys: Keys,
    signature: String,
}

/// All of it, as each of a person's devices keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Handles {
    mine: Option<Mine>,
    /// What the recovery words can prove to the directory, which says nothing of who
    /// this is. Unknown if they were last typed before there were handles.
    owner: Option<PublicKey>,
    /// A handle that may be ours, if only the answer was lost.
    claiming: Option<(String, Keys)>,
    /// By the directory's name for each.
    asks: BTreeMap<String, Ask>,
    /// By where the answer would be.
    asked: BTreeMap<String, Asked>,
    blocked: BTreeSet<PersonId>,
    recovery: Option<Recovery>,
}

impl Handles {
    pub fn merge(&mut self, other: &Self) {
        self.mine = self.mine.take().max(other.mine.clone());
        for (id, theirs) in &other.asks {
            let ours = self.asks.entry(id.clone()).or_insert(theirs.clone());
            if theirs.state > ours.state {
                *ours = theirs.clone();
            }
        }
        for (id, theirs) in &other.asked {
            let ours = self.asked.entry(id.clone()).or_insert(theirs.clone());
            ours.done |= theirs.done;
        }
        self.blocked.extend(&other.blocked);
        self.owner = self.owner.or(other.owner);
        // `recovery` and `claiming` are for the one device that's doing it.
    }

    fn forget_old(&mut self) {
        let recent = |at: u64| now().saturating_sub(at) < KEPT;
        self.asks.retain(|_, a| recent(a.at));
        self.asked.retain(|_, a| recent(a.at));
    }

    fn mine(&self) -> Option<(&Mine, &str)> {
        let mine = self.mine.as_ref()?;
        Some((mine, mine.name.as_deref()?))
    }

    fn change_mine(
        &mut self,
        name: Option<String>,
        keys: Keys,
        trusted: BTreeSet<DeviceId>,
        recoverable: bool,
    ) {
        let at = self.mine.as_ref().map_or(0, |m| m.at.saturating_add(1));
        self.mine = Some(Mine {
            at: now().max(at),
            name,
            keys,
            next: None,
            trusted,
            recoverable,
        });
    }

    /// There's something to ask the directory. Without, it never hears of us.
    fn is_used(&self) -> bool {
        self.mine().is_some()
            || self.recovery.is_some()
            || self.asks.values().any(|a| a.state == State::Accepted)
            || self.asked.values().any(|a| !a.done)
    }

    pub fn view(&self, lost: bool) -> (Option<HandleView>, Vec<AskView>, Vec<String>) {
        let handle = self.mine().map(|(mine, name)| HandleView {
            name: name.into(),
            lost,
            recoverable: mine.recoverable,
        });
        let mut seen = BTreeSet::new();
        let waiting = self.asks.iter().filter(|(_, a)| a.state == State::Waiting);
        let asks = waiting.filter_map(|(id, a)| {
            let card = &a.asking.as_ref()?.card;
            // However often they ask.
            seen.insert(card.list.person()).then(|| AskView {
                id: id.clone(),
                name: card.named.shown(),
            })
        });
        let asks = asks.collect();
        let asked = self.asked.values().filter(|a| !a.done);
        let asked: BTreeSet<_> = asked.map(|a| a.name.clone()).collect();
        (handle, asks, asked.into_iter().collect())
    }

    /// Take in a request, if it's one worth asking about.
    fn hear(&mut self, friends: &[PersonId], me: PersonId, id: &str, sealed: &str) -> Result<()> {
        if self.asks.contains_key(id) {
            return Ok(());
        }
        let (mine, name) = self.mine().context("no handle")?;
        let card = B64.decode(&open(&mine.keys.inbox, sealed)?)?;
        let asking: Asking = serde_json::from_slice(&card)?;
        asking.card.check(ASKS, name, &asking.to)?;
        let person = asking.card.list.person();
        ensure!(person != me, "it's from ourselves");
        ensure!(!self.blocked.contains(&person), "it's from someone blocked");
        let waiting = self.asks.values().filter(|a| a.asking.is_some()).count();
        ensure!(waiting < MAX_ASKS, "too many requests to keep");
        // Already a friend, who must have missed our answer.
        let known = friends.contains(&person);
        let ask = Ask {
            at: now(),
            state: [State::Waiting, State::Accepted][usize::from(known)],
            asking: Some(asking),
        };
        self.asks.insert(id.into(), ask);
        Ok(())
    }

    /// Every request by whoever sent this one, which are answered together.
    fn alike(&mut self, id: &str) -> Result<(Friend, Vec<&mut Ask>)> {
        let ask = self.asks.get(id).and_then(|a| a.asking.as_ref());
        let friend = ask.context("that request is gone")?.card.clone().friend();
        let person = friend.person();
        let all = self.asks.values_mut().filter(|a| {
            let by = a.asking.as_ref().map(|a| a.card.list.person());
            a.state == State::Waiting && by == Some(person)
        });
        Ok((friend, all.collect()))
    }
}

/// What to do with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Accept,
    /// Nobody is told.
    Ignore,
    /// And never hear from them again.
    Block,
}

pub(crate) fn reply(friends: &mut Friends, id: &str, reply: Reply) -> Result<()> {
    let (friend, asks) = friends.handles.alike(id)?;
    for ask in asks {
        match reply {
            Reply::Accept => ask.state = State::Accepted,
            Reply::Ignore | Reply::Block => (ask.state, ask.asking) = (State::Done, None),
        }
    }
    match reply {
        Reply::Accept => friends.add(friend)?,
        Reply::Block => drop(friends.handles.blocked.insert(friend.person())),
        Reply::Ignore => {}
    }
    Ok(())
}

/// Something only the holder of `key` could have asked for. See `signed` in
/// `directory.js`.
fn signed(key: &SecretKey, what: &str, at: u64, parts: &[&str]) -> String {
    let text = format!("spacetime directory v1\n{what}\n{at}\n{}", parts.join("\n"));
    B64.encode(&key.sign(text.as_bytes()).to_bytes())
}

/// Says what went wrong in a way that helps.
fn done((status, said): (u16, Value)) -> Result<Value> {
    match status {
        200 => Ok(said),
        409 => bail!("That handle isn’t available."),
        429 => bail!("That’s a lot for one day. Try again tomorrow."),
        403 => Err(NotYours.into()),
        _ => bail!("The directory couldn’t do that just now. Try again in a while."),
    }
}

#[derive(Debug)]
struct NotYours;

impl std::fmt::Display for NotYours {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The directory says that handle isn’t yours.")
    }
}

impl std::error::Error for NotYours {}

/// To do while the words are here, as they aren't kept. Unless they're `new`, they
/// may have had a handle, which is to come back along with everything else.
pub(crate) fn remember(friends: &mut Friends, words: &RecoveryWords, new: bool) -> Result<()> {
    let owner = blake3::derive_key(OWNER, &words.master_key().to_bytes());
    let owner = SecretKey::from_bytes(&owner);
    friends.handles.owner = Some(owner.public());
    if new {
        return Ok(());
    }
    let (at, keys) = (now(), Keys::new()?);
    let parts = [&*keys.keeper(), &keys.inbox()];
    let signature = signed(&owner, "recover", at, &parts);
    friends.handles.recovery = Some(Recovery {
        at,
        keys,
        signature,
    });
    Ok(())
}

/// Talking to the directory.
pub(crate) struct Talk<'a> {
    pub account: &'a Account,
    pub directory: Directory,
}

impl Talk<'_> {
    async fn say(&self, body: Value) -> Result<(u16, Value)> {
        let (status, said) = (self.directory)(body.to_string())
            .await
            .map_err(|e| e.context("Couldn’t reach the directory. Are you online?"))?;
        Ok((status, serde_json::from_str(&said).unwrap_or_default()))
    }

    fn devices(&self) -> Result<(PersonId, BTreeSet<DeviceId>)> {
        let known = self.account.known().borrow().clone();
        let list = known.context("this device isn't anybody's yet")?.list;
        let devices = list.devices().iter().map(|d| d.id).collect();
        Ok((list.person(), devices))
    }

    fn handles(&self) -> Result<Handles> {
        self.account.edit_friends(|f| Ok(f.handles.clone()))
    }

    pub async fn claim(&self, typed: &str) -> Result<()> {
        let name = parse(typed)?;
        ensure!(
            self.handles()?.mine().is_none(),
            "You already have a handle."
        );
        let (_, trusted) = self.devices()?;
        // Kept first, in case it's ours and we never hear.
        let (earlier, keys, owner) = self.account.edit_friends(|f| {
            let earlier = f.handles.claiming.take();
            let (again, earlier) = match earlier {
                Some((n, keys)) if n == name => (Some(keys), None),
                other => (None, other),
            };
            let keys = again.map_or_else(Keys::new, Ok)?;
            f.handles.claiming = Some((name.clone(), keys.clone()));
            Ok((earlier, keys, f.handles.owner))
        })?;
        if let Some((name, keys)) = earlier {
            self.give_up(&name, &keys).await?;
        }
        let recoverable = owner.is_some();
        let owner = owner.map_or_else(
            || Ok(B64.encode(&random()?)),
            |o| {
                let owner = format!("owner\n{}", B64.encode(o.as_bytes()));
                anyhow::Ok(B64.encode(&Sha256::digest(owner)))
            },
        )?;
        let at = now();
        let (keeper, inbox) = (keys.keeper(), keys.inbox());
        let parts = [&*name, &owner, &keeper, &inbox];
        let signature = signed(&keys.signer(), "claim", at, &parts);
        let body = json!({
            "do": "claim", "name": name, "owner": owner, "keeper": keeper, "inbox": inbox,
            "at": at, "signature": signature,
        });
        done(self.say(body).await?)?;
        self.account.edit_friends(|f| {
            f.handles.claiming = None;
            f.handles
                .change_mine(Some(name), keys, trusted, recoverable);
            Ok(())
        })
    }

    pub async fn release(&self) -> Result<()> {
        let handles = self.handles()?;
        let (mine, name) = handles.mine().context("You don’t have a handle.")?;
        self.give_up(name, &mine.keys).await?;
        self.account.edit_friends(|f| {
            f.handles
                .change_mine(None, Keys::new()?, BTreeSet::new(), false);
            Ok(())
        })
    }

    async fn give_up(&self, name: &str, keys: &Keys) -> Result<()> {
        let at = now();
        let signature = signed(&keys.signer(), "release", at, &[name]);
        let body = json!({
            "do": "release", "name": name, "keeper": keys.keeper(), "at": at,
            "signature": signature,
        });
        match done(self.say(body).await?) {
            // Not ours to give up, so there's nothing to keep either.
            Err(e) if !e.is::<NotYours>() => Err(e),
            _ => Ok(()),
        }
    }

    /// Ask whoever has a handle to be friends. Nobody can tell if anyone does.
    pub async fn ask(&self, typed: &str, me: Me) -> Result<()> {
        let name = parse(typed)?;
        let handles = self.handles()?;
        let own = handles.mine().is_some_and(|(_, own)| own == name);
        ensure!(!own, "That’s your own handle.");
        let secret = random()?;
        let to = public(&secret);
        let card = Card::new(me, ASKS, &name, &to);
        let card = B64.encode(&serde_json::to_vec(&Asking { card, to })?);
        ensure!(card.len() <= MAX_CARD, "your list of devices is too long");
        done(
            self.say(json!({ "do": "ask", "name": name, "card": card }))
                .await?,
        )?;
        self.account.edit_friends(|f| {
            let asked = Asked {
                at: now(),
                name,
                secret,
                done: false,
            };
            f.handles.asked.insert(place(&to), asked);
            Ok(())
        })
    }

    /// See to everything that's waiting. Returns whether the handle is still ours.
    pub async fn look(&self) -> Result<bool> {
        self.account.edit_friends(|f| {
            f.handles.forget_old();
            Ok(())
        })?;
        if !self.handles()?.is_used() {
            return Ok(true);
        }
        self.recover().await?;
        self.say_yes().await?;
        self.hear_yes().await?;
        match self.collect().await {
            Err(e) if e.is::<NotYours>() => Ok(false),
            other => other.map(|()| true),
        }
    }

    async fn recover(&self) -> Result<()> {
        let handles = self.handles()?;
        let (Some(r), Some(owner)) = (handles.recovery, handles.owner) else {
            return Ok(());
        };
        let (_, trusted) = self.devices()?;
        let body = json!({
            "do": "recover", "master": B64.encode(owner.as_bytes()), "at": r.at,
            "keeper": r.keys.keeper(), "inbox": r.keys.inbox(), "signature": r.signature,
        });
        let said = done(self.say(body).await?)?;
        let name = said["name"].as_str().map(parse).transpose()?;
        self.account.edit_friends(|f| {
            f.handles.recovery = None;
            if name.is_some() {
                f.handles.change_mine(name, r.keys, trusted, true);
            }
            Ok(())
        })
    }

    /// New keys, once a device that had them is no longer ours.
    async fn renew(&self) -> Result<()> {
        let (_, devices) = self.devices()?;
        let fresh = Keys::new()?;
        let mine = self.account.edit_friends(|f| {
            let Some(mine) = f.handles.mine.as_mut().filter(|m| m.name.is_some()) else {
                return Ok(None);
            };
            if mine.trusted.is_subset(&devices) {
                if mine.next.is_none() {
                    mine.trusted.extend(&devices);
                }
            } else if mine.next.is_none() {
                // Not any later for it: what another device got done counts for more.
                mine.next = Some(fresh);
            }
            Ok(Some(mine.clone()))
        })?;
        let Some(Mine {
            name: Some(name),
            keys,
            next: Some(next),
            recoverable,
            ..
        }) = mine
        else {
            return Ok(());
        };
        let at = now();
        let (keeper, inbox) = (next.keeper(), next.inbox());
        let signature = signed(&keys.signer(), "renew", at, &[&name, &keeper, &inbox]);
        let body = json!({
            "do": "renew", "name": name, "keeper": keys.keeper(), "next": keeper,
            "inbox": inbox, "at": at, "signature": signature,
        });
        done(self.say(body).await?)?;
        self.account.edit_friends(|f| {
            f.handles
                .change_mine(Some(name), next, devices, recoverable);
            Ok(())
        })
    }

    async fn collect(&self) -> Result<()> {
        // What waits is sealed to the old keys, so that comes first.
        let mut kept: Vec<String> = Vec::new();
        loop {
            let handles = self.handles()?;
            let Some((mine, name)) = handles.mine() else {
                return Ok(());
            };
            let at = now();
            let signature = signed(&mine.keys.signer(), "collect", at, &[name, &kept.join(",")]);
            let body = json!({
                "do": "collect", "name": name, "keeper": mine.keys.keeper(), "done": kept,
                "at": at, "signature": signature,
            });
            let said = done(self.say(body).await?)?;
            let asks = said["asks"].as_array().cloned().unwrap_or_default();
            if asks.is_empty() {
                break;
            }
            let (me, _) = self.devices()?;
            kept = self.account.edit_friends(|f| {
                let friends: Vec<_> = f.iter().map(Friend::person).collect();
                let mut kept = Vec::new();
                for ask in &asks {
                    let (Some(id), Some(sealed)) = (ask["id"].as_str(), ask["sealed"].as_str())
                    else {
                        continue;
                    };
                    if let Err(e) = f.handles.hear(&friends, me, id, sealed) {
                        log::debug!("not a request: {e:#}");
                    }
                    kept.push(id.to_string());
                }
                Ok(kept)
            })?;
            ensure!(!kept.is_empty(), "the directory said something unexpected");
        }
        self.say_yes().await?;
        self.renew().await
    }

    async fn say_yes(&self) -> Result<()> {
        for (id, ask) in self.handles()?.asks {
            let (State::Accepted, Some(asking)) = (ask.state, ask.asking) else {
                continue;
            };
            let card = Card::new(self.account.me()?, YES, "", &asking.to);
            let card = seal(&asking.to, &serde_json::to_vec(&card)?)?;
            let body = json!({ "do": "reply", "to": place(&asking.to), "card": card });
            done(self.say(body).await?)?;
            self.account.edit_friends(|f| {
                if let Some(ask) = f.handles.asks.get_mut(&id) {
                    (ask.state, ask.asking) = (State::Done, None);
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    async fn hear_yes(&self) -> Result<()> {
        let asked = self.handles()?.asked;
        let to: Vec<_> = asked.iter().filter(|(_, a)| !a.done).collect();
        for some in to.chunks(25) {
            let to: Vec<_> = some.iter().map(|(id, _)| *id).collect();
            let said = done(self.say(json!({ "do": "replies", "to": to })).await?)?;
            let mut heard = Vec::new();
            for (id, asked) in some {
                let Some(sealed) = said["replies"][id.as_str()].as_str() else {
                    continue;
                };
                let read = || {
                    let card: Card = serde_json::from_slice(&open(&asked.secret, sealed)?)?;
                    card.check(YES, "", &public(&asked.secret))?;
                    anyhow::Ok(card.friend())
                };
                let friend = read();
                self.account.edit_friends(|f| {
                    // Anything else left there is of no use, and goes too.
                    match friend {
                        Ok(friend) => {
                            f.add(friend)?;
                            if let Some(asked) = f.handles.asked.get_mut(*id) {
                                asked.done = true;
                            }
                        }
                        Err(e) => log::warn!("not an answer: {e:#}"),
                    }
                    Ok(())
                })?;
                heard.push(*id);
            }
            if !heard.is_empty() {
                let body = json!({ "do": "replies", "to": [], "done": heard });
                done(self.say(body).await?)?;
            }
        }
        Ok(())
    }
}

/// Give up on a request of ours.
pub(crate) fn forget(friends: &mut Friends, name: &str) {
    let asked = friends.handles.asked.values_mut();
    for asked in asked.filter(|a| a.name == name) {
        asked.done = true;
    }
}

/// Look for requests and answers, for as long as the app runs.
pub(crate) async fn run(account: Account) {
    loop {
        let looked = account.look().await;
        if let Err(e) = &looked {
            log::debug!("asking the directory: {e:#}");
        }
        let wait = if looked.is_ok() { EVERY } else { AGAIN };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = account.nudged() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use tempfile::{TempDir, tempdir};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;
    use tokio::process::{Child, Command};

    /// The real directory, but for where it keeps things.
    async fn directory() -> (Child, Directory) {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../relay/memory.js");
        let mut node = Command::new("node");
        let node = node.args([script, "0"]).kill_on_drop(true);
        let mut node = node.stdout(Stdio::piped()).spawn().expect("needs Node");
        let mut port = String::new();
        let mut said = BufReader::new(node.stdout.take().unwrap());
        said.read_line(&mut port).await.unwrap();
        let addr = format!("127.0.0.1:{}", port.trim());
        let post = move |body: String| {
            let addr = addr.clone();
            Box::pin(async move {
                let mut to = TcpStream::connect(addr).await?;
                let head = format!("POST / HTTP/1.0\r\nContent-Length: {}\r\n\r\n", body.len());
                to.write_all((head + &body).as_bytes()).await?;
                let mut answer = String::new();
                to.read_to_string(&mut answer).await?;
                let (head, body) = answer.split_once("\r\n\r\n").context("no answer")?;
                let status: u16 = head.split(' ').nth(1).context("no status")?.parse()?;
                anyhow::Ok((status, body.to_string()))
            }) as Pin<Box<dyn Future<Output = _> + Send>>
        };
        (node, Arc::new(post))
    }

    async fn become_one(words: &str, new: bool, name: &str, to: &Directory) -> (TempDir, Account) {
        let dir = tempdir().unwrap();
        let account = Account::open(dir.path().join("identity"), true);
        account.become_person(words, "laptop", new).await.unwrap();
        assert!(account.me().is_err(), "{name} has yet to give a name");
        account.use_directory(to.clone());
        (dir, account)
    }

    fn words() -> String {
        let words: Vec<_> = RecoveryWords::generate().unwrap().words().collect();
        words.join(" ")
    }

    async fn someone(name: &str, to: &Directory) -> (TempDir, Account) {
        become_one(&words(), true, name, to).await
    }

    fn friends(account: &Account) -> Vec<String> {
        let friends = account.view().friends;
        friends.into_iter().map(|f| f.name).collect()
    }

    #[test]
    fn what_a_handle_can_be() {
        assert_eq!(parse(" @Zach_2 ").unwrap(), "zach_2");
        for bad in ["", "ab", "1abc", "_abc", "a b c", "z\u{e4}ch", "a-b"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse(&"a".repeat(21)).is_err());
    }

    #[test]
    fn only_the_right_key_opens_it() {
        let (a, b) = (random().unwrap(), random().unwrap());
        let sealed = seal(&public(&a), b"hello").unwrap();
        assert_eq!(open(&a, &sealed).unwrap(), b"hello");
        assert!(open(&b, &sealed).is_err());
        assert!(open(&a, &sealed[..40]).is_err() && open(&a, "!").is_err());
        assert!(seal(&[0; 32], b"hello").is_err());
    }

    #[tokio::test]
    async fn friends_by_handle() {
        let (_node, to) = directory().await;
        let (_z, zach) = someone("Zach", &to).await;
        let (_a, ana) = someone("Ana", &to).await;
        zach.claim_handle("@Zach", "Zach").await.unwrap();
        assert!(zach.claim_handle("other", "Zach").await.is_err());
        let taken = ana
            .claim_handle("z_ach", "Ana")
            .await
            .unwrap_err()
            .to_string();
        let reserved = ana
            .claim_handle("admin", "Ana")
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(taken, reserved);

        ana.ask_handle("zach", "Ana").await.unwrap();
        ana.ask_handle("zach", "Ana").await.unwrap();
        ana.ask_handle("nobody_here", "Ana").await.unwrap();
        ana.look().await.unwrap();
        assert_eq!(ana.view().asked, ["nobody_here", "zach"]);
        assert!(friends(&ana).is_empty());

        zach.look().await.unwrap();
        let asks = zach.view().asks;
        assert_eq!(asks.len(), 1, "however often they ask");
        assert_eq!(asks[0].name, "Ana");
        assert!(friends(&zach).is_empty());
        zach.answer_ask(&asks[0].id, Reply::Accept, "Zach").unwrap();
        zach.look().await.unwrap();
        ana.look().await.unwrap();
        assert_eq!(
            (friends(&zach), friends(&ana)),
            (vec!["Ana".into()], vec!["Zach".into()])
        );
        assert!(zach.view().asks.is_empty());
        ana.forget_asking("nobody_here").unwrap();
        assert!(ana.view().asked.is_empty());
    }

    #[tokio::test]
    async fn a_no_is_silent_and_a_block_lasts() {
        let (_node, to) = directory().await;
        let (_z, zach) = someone("Zach", &to).await;
        let (_a, ana) = someone("Ana", &to).await;
        zach.claim_handle("zach", "Zach").await.unwrap();
        for reply in [Reply::Ignore, Reply::Block] {
            ana.ask_handle("zach", "Ana").await.unwrap();
            zach.look().await.unwrap();
            zach.answer_ask(&zach.view().asks[0].id, reply, "").unwrap();
            zach.look().await.unwrap();
            ana.look().await.unwrap();
            assert!(friends(&ana).is_empty() && zach.view().asks.is_empty());
        }
        ana.ask_handle("zach", "Ana").await.unwrap();
        zach.look().await.unwrap();
        assert!(zach.view().asks.is_empty());
    }

    #[tokio::test]
    async fn a_removed_device_loses_the_handle() {
        let (_node, to) = directory().await;
        let (_z, zach) = someone("Zach", &to).await;
        zach.claim_handle("zach", "Zach").await.unwrap();
        let keys = |a: &Account| {
            a.edit_friends(|f| Ok(f.handles.mine.clone().unwrap()))
                .unwrap()
        };
        let before = keys(&zach);
        zach.look().await.unwrap();
        assert_eq!(keys(&zach).keys, before.keys);
        let gone = SecretKey::generate().public();
        let had = zach.edit_friends(|f| {
            f.handles.mine.as_mut().unwrap().trusted.insert(gone);
            Ok(())
        });
        had.unwrap();
        zach.look().await.unwrap();
        let after = keys(&zach);
        assert!(after.keys != before.keys && after.next.is_none() && after > before);
        assert!(!after.trusted.contains(&gone));
        zach.look().await.unwrap();
        assert!(!zach.view().handle.unwrap().lost);

        // As the removed one would find.
        zach.edit_friends(|f| {
            f.handles.mine.as_mut().unwrap().keys = before.keys;
            Ok(())
        })
        .unwrap();
        zach.look().await.unwrap();
        assert!(zach.view().handle.unwrap().lost);
    }

    #[tokio::test]
    async fn the_words_bring_it_back() {
        let (_node, to) = directory().await;
        let words = words();
        let (_z, zach) = become_one(&words, true, "Zach", &to).await;
        zach.claim_handle("zach", "Zach").await.unwrap();
        let (_n, again) = become_one(&words, false, "Zach", &to).await;
        assert_eq!(again.view().handle, None);
        again.look().await.unwrap();
        let handle = again.view().handle.unwrap();
        assert!(handle.name == "zach" && handle.recoverable && !handle.lost);
        zach.look().await.unwrap();
        assert!(zach.view().handle.unwrap().lost);

        again.release_handle().await.unwrap();
        assert_eq!(again.view().handle, None);
        assert!(again.claim_handle("zach", "Zach").await.is_err());
        again.claim_handle("zach_two", "Zach").await.unwrap();
    }

    #[tokio::test]
    async fn a_lost_answer_loses_nothing() {
        let (_node, to) = directory().await;
        let (_z, zach) = someone("Zach", &to).await;
        let real = to.clone();
        zach.use_directory(Arc::new(move |body| {
            let real = real.clone();
            Box::pin(async move {
                real(body).await?;
                bail!("cut off")
            })
        }));
        assert!(zach.claim_handle("zach", "Zach").await.is_err());
        zach.use_directory(to.clone());
        zach.claim_handle("zach", "Zach").await.unwrap();
        zach.look().await.unwrap();
        assert!(!zach.view().handle.unwrap().lost);
    }

    #[test]
    fn devices_agree_on_it() {
        let keys = || Keys::new().unwrap();
        let mut a = Handles::default();
        a.change_mine(Some("zach".into()), keys(), BTreeSet::new(), true);
        let mut b = a.clone();
        // One began to change the keys, and the other got it done.
        a.mine.as_mut().unwrap().next = Some(keys());
        b.change_mine(Some("zach".into()), keys(), BTreeSet::new(), true);
        a.blocked.insert(PersonId(SecretKey::generate().public()));
        let (mut one, mut two) = (a.clone(), b.clone());
        one.merge(&b);
        two.merge(&a);
        assert_eq!(one, two);
        assert_eq!(one.mine, b.mine);
        assert_eq!(one.blocked, a.blocked);
    }
}
