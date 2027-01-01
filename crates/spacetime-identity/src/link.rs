//! Making another device yours.
//!
//! The new device shows a [`LinkCode`], as text or a QR code, and is reachable
//! under a key made from it. A device that is already yours dials that key. Both
//! show six digits, and nothing is signed until a person has said on *each* that
//! they match. The new one has to ask too, or whoever sat in between could make it
//! theirs while the old one was still waiting for an answer.
//!
//! ```text
//! old → new   Hello   who I am, a commitment to a random number, proof of the code
//! new → old   Reply   my own key and name, my random number, signed with that key
//! old → new   Reveal  the number I committed to
//!             both show digits made from all of the above
//! new → old   Ready   my person says they match
//! old → new   Welcome the device list, now with you on it
//! new → old   Done    saved
//! ```
//!
//! Committing first means that someone in between, who has to answer each side
//! before knowing its number, gets one guess in a million rather than as many as
//! they can compute.

use crate::identity::{Identity, ensure_joinable};
use crate::list::{DeviceId, DeviceList, PersonId, device_name};
use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::endpoint::{
    ConnectError, ConnectWithOptsError, Connection, Incoming, RecvStream, SendStream,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, Signature};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use spacetime_wormhole::{bind_endpoint, bind_endpoint_as, dialable};
use std::fmt;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use tokio::time::{Instant, sleep, timeout};

const LINK_ALPN: &[u8] = b"spacetime/link/1";

/// How long a code works for.
pub const CODE_LASTS: Duration = Duration::from_secs(10 * 60);
/// For a device to be found.
pub(crate) const DIAL: Duration = Duration::from_secs(30);
/// For a code that nobody seems to be showing to turn up. Where its device is gets
/// known a few seconds after it's shown, and it can be typed in sooner than that.
const TURNS_UP: Duration = Duration::from_secs(12);
/// For the other app to answer.
pub(crate) const ANSWER: Duration = Duration::from_secs(10);
/// For the other person to compare digits.
pub(crate) const COMPARE: Duration = Duration::from_secs(5 * 60);

const MAX_MESSAGE: usize = 1024 * 1024;
const REFUSED: u32 = 1;

type Hash = [u8; 32];

/// Twelve letters and digits, good for one link. Without I, L, O and U, which are
/// easily misread.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkCode(String);

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 12;

impl LinkCode {
    pub(crate) fn generate() -> Result<Self> {
        let random: [u8; CODE_LEN] = random()?;
        let letter = |b: u8| char::from(ALPHABET[usize::from(b % 32)]);
        Ok(Self(random.into_iter().map(letter).collect()))
    }

    /// The key the new device answers to.
    pub(crate) fn key(&self) -> SecretKey {
        SecretKey::from_bytes(&self.derive("spacetime 2026-12 link code address v1"))
    }

    /// Shows that whoever says `hello` knows the code.
    pub(crate) fn proof(
        &self,
        new: EndpointId,
        old: EndpointId,
        commitment: &Hash,
    ) -> blake3::Hash {
        let key = self.derive("spacetime 2026-12 link code proof v1");
        let mut hasher = blake3::Hasher::new_keyed(&key);
        for part in [new.as_bytes(), old.as_bytes(), commitment] {
            hasher.update(part);
        }
        hasher.finalize()
    }

    fn derive(&self, context: &str) -> Hash {
        blake3::derive_key(context, self.0.as_bytes())
    }
}

impl fmt::Display for LinkCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}-{}", &self.0[..4], &self.0[4..8], &self.0[8..])
    }
}

impl FromStr for LinkCode {
    type Err = anyhow::Error;

    fn from_str(typed: &str) -> Result<Self> {
        let mut code = String::new();
        for c in typed.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            ensure!(
                c.is_ascii() && ALPHABET.contains(&(c as u8)),
                "“{c}” is never in a link code"
            );
            code.push(c);
        }
        ensure!(
            code.len() == CODE_LEN,
            "a link code is {CODE_LEN} letters and digits, and this is {}",
            code.len()
        );
        Ok(Self(code))
    }
}

#[derive(Serialize, Deserialize)]
struct Hello {
    person: PersonId,
    commitment: Hash,
    proof: Hash,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    device: DeviceId,
    name: String,
    nonce: Hash,
    signature: Signature,
}

#[derive(Serialize, Deserialize)]
struct Reveal {
    nonce: Hash,
}

#[derive(Serialize, Deserialize)]
struct Ready;

#[derive(Serialize, Deserialize)]
struct Welcome {
    list: DeviceList,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Done;

pub(crate) fn hash(context: &str, parts: &[&[u8]]) -> Hash {
    let mut hasher = blake3::Hasher::new_derive_key(context);
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher.finalize().into()
}

fn commitment(person: PersonId, old: EndpointId, nonce: &Hash) -> Hash {
    let person = person.0;
    hash(
        "spacetime 2026-12 link commitment v1",
        &[person.as_bytes(), old.as_bytes(), nonce],
    )
}

/// What the new device signs, to show that its key is its own.
fn reply_hash(new: EndpointId, old: EndpointId, hello: &Hello, reply: &Reply) -> Hash {
    hash(
        "spacetime 2026-12 link reply v1",
        &[
            new.as_bytes(),
            old.as_bytes(),
            hello.person.0.as_bytes(),
            &hello.commitment,
            reply.device.as_bytes(),
            reply.name.as_bytes(),
            &reply.nonce,
        ],
    )
}

/// The same six digits on both devices, if there is nobody in between.
fn digits(reply_hash: &Hash, nonce: &Hash) -> String {
    let hash = hash("spacetime 2026-12 link digits v1", &[reply_hash, nonce]);
    let number = u64::from_le_bytes(hash[..8].try_into().expect("8 bytes"));
    format!("{:06}", number % 1_000_000)
}

/// An endpoint that says goodbye however it goes, so that the other device isn't
/// left waiting when this one gives up.
pub(crate) struct Live(pub Endpoint);

impl Deref for Live {
    type Target = Endpoint;

    fn deref(&self) -> &Endpoint {
        &self.0
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let endpoint = self.0.clone();
            runtime.spawn(async move { endpoint.close().await });
        }
    }
}

/// Connect to whoever shows a code, looking again for a while if they aren't known
/// of yet.
pub(crate) async fn reach(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
) -> Result<Connection> {
    let from = Instant::now();
    let found = timeout(DIAL, async {
        loop {
            match endpoint.connect(addr.clone(), alpn).await {
                Err(ConnectError::Connect {
                    source: ConnectWithOptsError::NoAddress { .. },
                    ..
                }) if from.elapsed() < TURNS_UP => sleep(Duration::from_secs(1)).await,
                done => return done,
            }
        }
    });
    Ok(found.await.map_err(|_| anyhow!("it took too long"))??)
}

/// The new device, waiting to be found.
pub struct Joining {
    dir: PathBuf,
    name: String,
    code: LinkCode,
    endpoint: Live,
    local: bool,
}

impl Joining {
    /// Start waiting. `dir` is where the identity will be kept. `local` only
    /// reaches devices on this machine, for tests.
    pub async fn open(dir: &Path, name: &str, local: bool) -> Result<Self> {
        // Whether it may be joined depends on who asks, but it has to be readable.
        Identity::load(dir)?;
        let code = LinkCode::generate()?;
        let endpoint = bind_endpoint_as(code.key(), vec![LINK_ALPN.to_vec()], local).await?;
        Ok(Self {
            dir: dir.to_path_buf(),
            name: device_name(name),
            code,
            endpoint: Live(endpoint),
            local,
        })
    }

    pub fn code(&self) -> &LinkCode {
        &self.code
    }

    /// Where this is, once it can be reached. The code alone is enough to find it
    /// over the internet.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        dialable(&self.endpoint, self.local).await
    }

    /// Wait for a device that knows the code. Others are turned away.
    pub async fn wait(self) -> Result<Asked> {
        let found = timeout(CODE_LASTS, async {
            while let Some(incoming) = self.endpoint.accept().await {
                match timeout(ANSWER, self.meet(incoming)).await {
                    Ok(Ok(met)) => return Ok(met),
                    Ok(Err(e)) => log::debug!("not a device to link with: {e:#}"),
                    Err(_) => log::debug!("a device to link with went quiet"),
                }
            }
            bail!("linking was stopped")
        });
        let (pipe, key, person, digits) = found
            .await
            .context("this code has run out: make a new one")??;
        Ok(Asked {
            dir: self.dir,
            key,
            person,
            digits,
            pipe,
            endpoint: self.endpoint,
        })
    }

    async fn meet(&self, incoming: Incoming) -> Result<(Pipe, SecretKey, PersonId, String)> {
        let conn = incoming.await?;
        let (send, recv) = conn.accept_bi().await?;
        let mut pipe = Pipe { conn, send, recv };
        let (new, old) = (self.endpoint.id(), pipe.conn.remote_id());

        let hello: Hello = pipe.read().await?;
        // Comparing a `blake3::Hash` takes as long whether or not it matches.
        ensure!(
            self.code.proof(new, old, &hello.commitment) == blake3::Hash::from(hello.proof),
            "it doesn't know the code"
        );
        ensure_joinable(&self.dir, hello.person)?;
        let key = SecretKey::generate();
        let mut reply = Reply {
            device: key.public(),
            name: self.name.clone(),
            nonce: random()?,
            signature: Signature::from_bytes(&[0; Signature::LENGTH]),
        };
        let agreed = reply_hash(new, old, &hello, &reply);
        reply.signature = key.sign(&agreed);
        pipe.write(&reply).await?;

        let Reveal { nonce } = pipe.read().await?;
        ensure!(
            commitment(hello.person, old, &nonce) == hello.commitment,
            "it changed its number"
        );
        Ok((pipe, key, hello.person, digits(&agreed, &nonce)))
    }
}

/// The new device, once a device that knows the code has found it.
pub struct Asked {
    dir: PathBuf,
    key: SecretKey,
    person: PersonId,
    digits: String,
    pipe: Pipe,
    endpoint: Live,
}

impl Asked {
    /// To compare with those on the other device.
    pub fn digits(&self) -> &str {
        &self.digits
    }

    /// The digits match. Becomes the person's device once they say so on the
    /// other one too.
    pub async fn accept(mut self) -> Result<Identity> {
        let joined = self.join().await;
        self.pipe.conn.close(0u32.into(), b"");
        self.endpoint.close().await;
        joined
    }

    async fn join(&mut self) -> Result<Identity> {
        self.pipe.write(&Ready).await?;
        let Welcome { list } = self.pipe.read_within(COMPARE).await?;
        ensure!(
            list.person() == self.person,
            "the other device sent someone else's list"
        );
        let identity = Identity::join(&self.dir, self.key.clone(), list)?;
        // Saved, so this is a success whether or not the other one hears of it.
        if let Err(e) = self.pipe.say_done().await {
            log::warn!("linked, but couldn't say so: {e:#}");
        }
        Ok(identity)
    }

    /// The digits don't match.
    pub async fn refuse(self) {
        refuse(&self.pipe.conn, &self.endpoint).await;
    }
}

/// A device that is already the person's, having found the new one.
pub struct Linking {
    person: PersonId,
    device: DeviceId,
    name: String,
    digits: String,
    pipe: Pipe,
    endpoint: Live,
}

impl Linking {
    /// Find the device showing `code`.
    pub async fn find(identity: &Identity, code: &LinkCode) -> Result<Self> {
        Self::dial(identity, code, code.key().public().into(), false).await
    }

    /// Find it on this machine, at an address from [`Joining::addr`]. For tests.
    pub async fn find_local(
        identity: &Identity,
        code: &LinkCode,
        addr: EndpointAddr,
    ) -> Result<Self> {
        Self::dial(identity, code, addr, true).await
    }

    async fn dial(
        identity: &Identity,
        code: &LinkCode,
        addr: EndpointAddr,
        local: bool,
    ) -> Result<Self> {
        ensure!(
            identity.is_current(),
            "this device is no longer on your list"
        );
        let endpoint = Live(bind_endpoint(local).await?);
        let found = Self::meet(identity.person(), code, addr, &endpoint).await;
        let (pipe, reply, digits) = found?;
        Ok(Self {
            person: identity.person(),
            device: reply.device,
            name: reply.name,
            digits,
            pipe,
            endpoint,
        })
    }

    async fn meet(
        person: PersonId,
        code: &LinkCode,
        addr: EndpointAddr,
        endpoint: &Endpoint,
    ) -> Result<(Pipe, Reply, String)> {
        let conn = reach(endpoint, addr, LINK_ALPN)
            .await
            .context("can't find a device showing that code")?;
        let (send, recv) = conn.open_bi().await?;
        let mut pipe = Pipe { conn, send, recv };
        let (new, old) = (pipe.conn.remote_id(), endpoint.id());

        let nonce = random()?;
        let commitment = commitment(person, old, &nonce);
        let hello = Hello {
            person,
            commitment,
            proof: code.proof(new, old, &commitment).into(),
        };
        pipe.write(&hello).await?;
        let reply: Reply = pipe.read_within(ANSWER).await?;
        ensure!(
            device_name(&reply.name) == reply.name,
            "the new device has a name that can't be shown"
        );
        let agreed = reply_hash(new, old, &hello, &reply);
        reply
            .device
            .verify(&agreed, &reply.signature)
            .ok()
            .context("the new device couldn't prove its key is its own")?;
        pipe.write(&Reveal { nonce }).await?;
        let digits = digits(&agreed, &nonce);
        Ok((pipe, reply, digits))
    }

    /// To compare with those on the new device.
    pub fn digits(&self) -> &str {
        &self.digits
    }

    /// What the new device calls itself.
    pub fn device_name(&self) -> &str {
        &self.name
    }

    /// The digits match. Adds the device once they say so there too.
    pub async fn confirm(mut self, identity: &mut Identity) -> Result<()> {
        let added = self.add(identity).await;
        self.pipe.conn.close(0u32.into(), b"");
        self.endpoint.close().await;
        added
    }

    async fn add(&mut self, identity: &mut Identity) -> Result<()> {
        ensure!(
            identity.person() == self.person,
            "this device has become someone else's"
        );
        let Ready = self.pipe.read_within(COMPARE).await?;
        // Saved here first: a device that is on the list but never heard can be
        // removed, but one that thinks it is and isn't would be a puzzle.
        identity.add(self.device, &self.name)?;
        let list = identity.list().clone();
        let sent = async {
            self.pipe.write(&Welcome { list }).await?;
            self.pipe.read_within::<Done>(ANSWER).await
        };
        sent.await.map(|Done| ()).with_context(|| {
            format!(
                "{} is on your list, but didn't say it had finished. If it hasn't, remove it and link it again",
                self.name
            )
        })
    }

    /// The digits don't match, or this isn't wanted after all.
    pub async fn refuse(self) {
        refuse(&self.pipe.conn, &self.endpoint).await;
    }
}

pub(crate) async fn refuse(conn: &Connection, endpoint: &Endpoint) {
    conn.close(REFUSED.into(), b"refused");
    endpoint.close().await;
}

/// Length-prefixed JSON, both ways.
pub(crate) struct Pipe {
    pub conn: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
}

impl Pipe {
    pub async fn write(&mut self, message: &impl Serialize) -> Result<()> {
        let json = serde_json::to_vec(message)?;
        ensure!(json.len() <= MAX_MESSAGE, "too much to send");
        let frame = [&(json.len() as u32).to_be_bytes()[..], &json].concat();
        let sent = self.send.write_all(&frame).await;
        sent.map_err(|e| self.ended(e.into()))
    }

    pub async fn read<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut len = [0; 4];
        if let Err(e) = self.recv.read_exact(&mut len).await {
            return Err(self.ended(e.into()));
        }
        let len = u32::from_be_bytes(len) as usize;
        ensure!(len <= MAX_MESSAGE, "{len}-byte message");
        let mut json = vec![0; len];
        if let Err(e) = self.recv.read_exact(&mut json).await {
            return Err(self.ended(e.into()));
        }
        serde_json::from_slice(&json).context("the other device said something unexpected")
    }

    pub async fn read_within<T: DeserializeOwned>(&mut self, limit: Duration) -> Result<T> {
        timeout(limit, self.read())
            .await
            .context("the other device didn't answer")?
    }

    /// Say so, and wait until it has been heard.
    pub async fn say_done(&mut self) -> Result<()> {
        self.write(&Done).await?;
        self.send.finish()?;
        timeout(ANSWER, self.send.stopped())
            .await
            .context("no answer")??;
        Ok(())
    }

    /// Why the other device stopped, as well as can be told.
    fn ended(&self, e: anyhow::Error) -> anyhow::Error {
        if self.refused() {
            anyhow!("the other device said the digits don't match")
        } else {
            e.context("lost the other device")
        }
    }

    /// Whether the other's person said no.
    pub fn refused(&self) -> bool {
        use iroh::endpoint::ConnectionError::ApplicationClosed;
        matches!(self.conn.close_reason(), Some(ApplicationClosed(c)) if c.error_code == REFUSED.into())
    }
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("no randomness: {e}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_being_read_out_and_typed() {
        let code = LinkCode::generate().unwrap();
        assert_eq!(code.to_string().len(), 14);
        assert!(code.to_string().parse::<LinkCode>().unwrap() == code);
        let typed: LinkCode = " o1il-abcd efgh".parse().unwrap();
        assert_eq!(typed.to_string(), "0111-ABCD-EFGH");
        assert!("ABCD".parse::<LinkCode>().is_err());
        assert!("ABCD-EFGH-JKMU".parse::<LinkCode>().is_err());
        assert!("ABCD-EFGH-JKMé".parse::<LinkCode>().is_err());
    }

    /// As when it's typed in before the other device is known of.
    #[tokio::test]
    async fn a_code_used_at_once_is_looked_for_again() {
        let code = LinkCode::generate().unwrap();
        let shown = bind_endpoint_as(code.key(), vec![LINK_ALPN.to_vec()], true);
        let shown = shown.await.unwrap();
        let addr = dialable(&shown, true).await.unwrap();
        let known = iroh::address_lookup::memory::MemoryLookup::new();
        let asker = bind_endpoint(true).await.unwrap();
        asker.address_lookup().unwrap().add(known.clone());

        let (found, (), came) = tokio::join!(
            reach(&asker, code.key().public().into(), LINK_ALPN),
            async {
                sleep(Duration::from_millis(1500)).await;
                known.add_endpoint_info(addr);
            },
            async { shown.accept().await.unwrap().await },
        );
        assert_eq!(found.unwrap().remote_id(), code.key().public());
        came.unwrap();
    }

    /// Someone who has the code sits in between, playing each side to the other.
    #[tokio::test]
    async fn someone_in_between_shows_up_in_the_digits() {
        let (a, b, m) = (dir(), dir(), dir());
        let (mine, _) = Identity::create(a.path(), "laptop").unwrap();
        let (theirs, _) = Identity::create(m.path(), "attacker").unwrap();
        let joining = Joining::open(b.path(), "phone", true).await.unwrap();
        let code = joining.code().clone();
        let addr = joining.addr().await.unwrap();

        // The attacker answers to the same key, for the old device to find.
        let mut between = Joining::open(&m.path().join("x"), "phone", true)
            .await
            .unwrap();
        let answering = bind_endpoint_as(code.key(), vec![LINK_ALPN.to_vec()], true);
        between.endpoint = Live(answering.await.unwrap());
        between.code = code.clone();
        let between_addr = between.addr().await.unwrap();

        let (asked, to_new, fooled, old) = tokio::join!(
            joining.wait(),
            Linking::find_local(&theirs, &code, addr),
            between.wait(),
            Linking::find_local(&mine, &code, between_addr),
        );
        let (asked, old) = (asked.unwrap(), old.unwrap());
        assert_eq!(asked.digits(), to_new.unwrap().digits());
        assert_eq!(old.digits(), fooled.unwrap().digits());
        // One time in a million these are equal by chance.
        assert_ne!(asked.digits(), old.digits());
    }

    #[tokio::test]
    async fn a_number_cannot_be_changed_after_committing_to_it() {
        let b = dir();
        let joining = Joining::open(b.path(), "phone", true).await.unwrap();
        let (code, addr) = (joining.code().clone(), joining.addr().await.unwrap());
        let a = dir();
        let (mine, _) = Identity::create(a.path(), "laptop").unwrap();

        let cheat = async {
            let endpoint = bind_endpoint(true).await.unwrap();
            let conn = endpoint.connect(addr.clone(), LINK_ALPN).await.unwrap();
            let (send, recv) = conn.open_bi().await.unwrap();
            let mut pipe = Pipe { conn, send, recv };
            let (new, old) = (pipe.conn.remote_id(), endpoint.id());
            let commitment = commitment(mine.person(), old, &[1; 32]);
            let proof = code.proof(new, old, &commitment).into();
            let person = mine.person();
            let hello = Hello {
                person,
                commitment,
                proof,
            };
            pipe.write(&hello).await.unwrap();
            pipe.read::<Reply>().await.unwrap();
            pipe.write(&Reveal { nonce: [2; 32] }).await.unwrap();
            assert!(pipe.read::<Ready>().await.is_err());
            // It is turned away, and the code still works.
            Linking::find_local(&mine, &code, addr).await.unwrap()
        };
        let (asked, linking) = tokio::join!(joining.wait(), cheat);
        assert_eq!(asked.unwrap().digits(), linking.digits());
    }

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }
}
