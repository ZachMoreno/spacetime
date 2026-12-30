//! Two people becoming friends, both with Spacetime open.
//!
//! One shows a code, made and found as in [`link`](crate::link), and gives it to
//! the other. Whoever has it is who it was given to, so there are no digits to
//! compare, but whoever showed it still says yes once they see who it is.
//!
//! ```text
//! asker → shower   Card   who I am, signed by this device, and proof of the code
//! shower → asker   Card   the same, once they've said yes
//! asker → shower   Done   saved
//! ```

use crate::friends::{Friend, Named};
use crate::link::{ANSWER, CODE_LASTS, COMPARE, DIAL, Done, LinkCode, Live, Pipe, hash};
use crate::list::DeviceList;
use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::endpoint::Incoming;
use iroh::{EndpointAddr, EndpointId, PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::{bind_endpoint, bind_endpoint_as};
use tokio::time::timeout;

const ALPN: &[u8] = b"spacetime/befriend/1";

#[derive(Serialize, Deserialize)]
struct Card {
    named: Named,
    list: DeviceList,
    device: PublicKey,
    signature: Signature,
    proof: [u8; 32],
}

/// Ties a card to this one meeting, so that it can't be used in another.
fn meeting(shower: EndpointId, asker: EndpointId, says: &[u8], named: &Named) -> [u8; 32] {
    let name = serde_json::to_vec(named).expect("plain data can be written");
    hash(
        "spacetime 2026-12 friend card v1",
        &[shower.as_bytes(), asker.as_bytes(), says, &name],
    )
}

const ASKER: &[u8] = b"asker";
const SHOWER: &[u8] = b"shower";

/// Who we are, as told to someone becoming a friend.
#[derive(Clone)]
pub(crate) struct Me {
    pub named: Named,
    pub key: SecretKey,
    pub list: DeviceList,
}

impl Me {
    fn card(&self, code: &LinkCode, shower: EndpointId, asker: EndpointId, says: &[u8]) -> Card {
        let meeting = meeting(shower, asker, says, &self.named);
        Card {
            named: self.named.clone(),
            list: self.list.clone(),
            device: self.key.public(),
            signature: self.key.sign(&meeting),
            proof: code.proof(shower, asker, &meeting).into(),
        }
    }
}

impl Card {
    fn check(
        self,
        me: &Me,
        code: &LinkCode,
        (shower, asker): (EndpointId, EndpointId),
        says: &[u8],
    ) -> Result<Friend> {
        let meeting = meeting(shower, asker, says, &self.named);
        ensure!(
            code.proof(shower, asker, &meeting) == blake3::Hash::from(self.proof),
            "they don't know the code"
        );
        let signed = self.device.verify(&meeting, &self.signature);
        ensure!(
            signed.is_ok() && self.list.contains(self.device),
            "they couldn't prove who they are"
        );
        ensure!(self.list.person() != me.list.person(), "that's you");
        ensure!(!self.named.shown().is_empty(), "they have no name");
        Ok(Friend::new(self.named, self.list))
    }
}

/// Whoever shows a code, waiting for the other.
pub(crate) struct Offer {
    me: Me,
    code: LinkCode,
    pub endpoint: Live,
}

impl Offer {
    pub async fn open(me: Me, local: bool) -> Result<Self> {
        let code = LinkCode::generate()?;
        let endpoint = bind_endpoint_as(code.key(), vec![ALPN.to_vec()], local).await?;
        Ok(Self {
            me,
            code,
            endpoint: Live(endpoint),
        })
    }

    pub fn code(&self) -> &LinkCode {
        &self.code
    }

    pub async fn wait(self) -> Result<Asker> {
        let found = timeout(CODE_LASTS, async {
            while let Some(incoming) = self.endpoint.accept().await {
                match timeout(ANSWER, self.meet(incoming)).await {
                    Ok(Ok(met)) => return Ok(met),
                    Ok(Err(e)) => log::debug!("not someone to befriend: {e:#}"),
                    Err(_) => log::debug!("someone to befriend went quiet"),
                }
            }
            bail!("it was stopped")
        });
        let (pipe, friend) = found
            .await
            .context("this code has run out: make a new one")??;
        Ok(Asker {
            offer: self,
            pipe,
            friend,
        })
    }

    async fn meet(&self, incoming: Incoming) -> Result<(Pipe, Friend)> {
        let conn = incoming.await?;
        let (send, recv) = conn.accept_bi().await?;
        let mut pipe = Pipe { conn, send, recv };
        let ends = (self.endpoint.id(), pipe.conn.remote_id());
        let card: Card = pipe.read().await?;
        let friend = card.check(&self.me, &self.code, ends, ASKER)?;
        Ok((pipe, friend))
    }
}

/// Someone who has the code, and would like to be friends.
pub(crate) struct Asker {
    offer: Offer,
    pipe: Pipe,
    pub friend: Friend,
}

impl Asker {
    pub async fn accept(mut self) -> Result<Friend> {
        let Offer { me, code, endpoint } = &self.offer;
        let card = me.card(code, endpoint.id(), self.pipe.conn.remote_id(), SHOWER);
        self.pipe.write(&card).await?;
        let done = self.pipe.read_within::<Done>(ANSWER).await;
        done.context("they left before it was finished")?;
        self.pipe.conn.close(0u32.into(), b"");
        Ok(self.friend)
    }

    pub async fn refuse(self) {
        crate::link::refuse(&self.pipe.conn, &self.offer.endpoint).await;
    }
}

/// Become friends with whoever shows `code`, once they say yes.
pub(crate) async fn ask(
    me: &Me,
    code: &LinkCode,
    addr: Option<EndpointAddr>,
    save: impl FnOnce(Friend) -> Result<()>,
) -> Result<String> {
    let endpoint = Live(bind_endpoint(addr.is_some()).await?);
    let addr = addr.unwrap_or_else(|| code.key().public().into());
    let conn = timeout(DIAL, endpoint.connect(addr, ALPN))
        .await
        .map_err(|_| anyhow!("it took too long"))
        .and_then(|c| Ok(c?))
        .context("can't find anyone showing that code")?;
    let (send, recv) = conn.open_bi().await?;
    let mut pipe = Pipe { conn, send, recv };
    let ends = (pipe.conn.remote_id(), endpoint.id());
    pipe.write(&me.card(code, ends.0, ends.1, ASKER)).await?;
    let card = pipe.read_within::<Card>(COMPARE).await;
    let card = card.map_err(|e| {
        if pipe.refused() {
            anyhow!("they said no")
        } else {
            e
        }
    })?;
    let friend = card.check(me, code, ends, SHOWER)?;
    let name = friend.named.shown();
    save(friend)?;
    // Saved, so this is a success whether or not they hear of it.
    if let Err(e) = pipe.say_done().await {
        log::warn!("friends, but couldn't say so: {e:#}");
    }
    Ok(name)
}
