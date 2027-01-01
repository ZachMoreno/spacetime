//! Which friends have Spacetime open.
//!
//! Every device keeps a connection to each of its friends' devices, under the
//! keys they are known by, and a friend is online while there is one. On it they
//! say who they are, and say it again when that changes. Like
//! [`sync`](crate::sync), all of it goes through a relay, so friends don't learn
//! each other's network address by it.

use crate::account::{Account, Answer, CallState, Calling, Known};
use crate::friends::{Listed, Named};
use crate::list::{DeviceId, DeviceList, PersonId};
use crate::profile::{Edition, Offered, Place};
use crate::sync::{AGAIN, EXCHANGE, address, read, write};
use crate::wake::Wakes;
use anyhow::{Context, Result, bail};
use iroh::Endpoint;
use iroh::endpoint::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

pub(crate) const ALPN: &[u8] = b"spacetime/friends/1";

/// Who someone is, and how to reach them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Card {
    pub named: Named,
    pub list: DeviceList,
    /// Of the devices on it that can be rung while closed.
    pub wakes: Wakes,
    /// Their page. Versions without any don't say.
    #[serde(default)]
    pub page: Option<Offered>,
    /// Whether they may be on our Top 8. Versions that can't ask don't say.
    #[serde(default)]
    pub listed: Option<Listed>,
    /// Theirs, which isn't in the page as it changes by itself, such as when
    /// someone on it would rather not be.
    #[serde(default)]
    pub top: Vec<Place>,
}

#[derive(Serialize, Deserialize)]
enum Message {
    /// Who I am. Always the first.
    Greeting(Box<Card>),
    /// Come to the session with this `code`.
    Ring { call: String, code: String },
    /// Someone answered on another device, or the caller gave up.
    StopRinging { call: String },
    /// They're coming, as this guest of the session's, or not at all.
    Answer { call: String, guest: Option<String> },
}

/// For a page, which over a slow relay is a lot to send.
pub(crate) const PAGE: Duration = Duration::from_secs(180);

/// Keep trying every friend's devices, until dropped.
pub(crate) async fn run(account: Account, endpoint: Endpoint) {
    let mut known = account.known();
    let mut trying = JoinSet::new();
    let mut devices: HashMap<DeviceId, AbortHandle> = HashMap::new();
    loop {
        let wanted: Vec<DeviceId> = match &*known.borrow_and_update() {
            Some(k) => {
                let lists = k.friends.iter().map(|f| f.list.devices());
                lists.flatten().map(|d| d.id).collect()
            }
            None => Vec::new(),
        };
        devices.retain(|id, task| {
            let keep = wanted.contains(id);
            if !keep {
                task.abort();
            }
            keep
        });
        for id in wanted {
            devices.entry(id).or_insert_with(|| {
                trying.spawn(keep_trying(account.clone(), endpoint.clone(), id))
            });
        }
        while trying.try_join_next().is_some() {}
        if known.changed().await.is_err() {
            return;
        }
    }
}

async fn keep_trying(account: Account, endpoint: Endpoint, id: DeviceId) {
    let mut tries = 0;
    loop {
        // They may have reached us first, and one connection is enough.
        if !account.is_open(id) {
            match timeout(EXCHANGE, endpoint.connect(address(id), ALPN)).await {
                Ok(Ok(conn)) => match hold(&account, conn, true).await {
                    Ok(()) => tries = 0,
                    Err(e) => log::debug!("a friend's device: {e:#}"),
                },
                // Most likely it isn't open.
                Ok(Err(e)) => log::debug!("reaching {}: {e:#}", id.fmt_short()),
                Err(_) => log::debug!("reaching {} took too long", id.fmt_short()),
            }
        }
        tokio::time::sleep(AGAIN[tries.min(AGAIN.len() - 1)]).await;
        tries += 1;
    }
}

/// Be online to each other for as long as the connection lasts.
pub(crate) async fn hold(account: &Account, conn: Connection, dialed: bool) -> Result<()> {
    let from = conn.remote_id();
    let mut known = account.known();
    let mut said = None;
    // Whoever was dialed waits to hear that this is a friend first.
    if dialed {
        let now = known.borrow_and_update().clone();
        greet(&conn, now, &mut said).await?;
    }
    let offered = watch::Sender::new(None);
    let person = timeout(EXCHANGE, meet(account, &conn, &offered)).await;
    let person = person.context("they said nothing")??;
    let _open = account.opened(from, person);
    if !dialed {
        let now = known.borrow_and_update().clone();
        greet(&conn, now, &mut said).await?;
    }
    let (mut calling, mut answers) = (account.calling(), account.answers());
    // Neither starts over because of the other, which would lose what was
    // half heard.
    let hearing = async {
        loop {
            hear(account, &conn, &offered).await?;
        }
    };
    let telling = async {
        let mut rung: Option<String> = None;
        loop {
            let now = known.borrow_and_update().clone();
            let friend = now.as_ref().and_then(|k| k.friends.get(person));
            if !friend.is_some_and(|f| f.list.contains(from)) {
                conn.close(0u32.into(), b"");
                return Ok(());
            }
            greet(&conn, now, &mut said).await?;

            let call = calling.borrow_and_update().clone();
            let call = call.filter(|c| c.person == person && c.state == CallState::Ringing);
            if rung.as_ref() != call.as_ref().map(|c| &c.id) {
                if let Some(call) = rung.take() {
                    say(&conn, &Message::StopRinging { call }).await?;
                }
                if let Some(Calling { id, code, .. }) = call {
                    rung = Some(id.clone());
                    say(&conn, &Message::Ring { call: id, code }).await?;
                }
            }
            tokio::select! {
                changed = known.changed() => changed?,
                changed = calling.changed() => changed?,
                answer = answers.recv() => match answer {
                    Ok(Answer { to, call, guest }) if to == from => {
                        say(&conn, &Message::Answer { call, guest }).await?;
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(e) => return Err(e.into()),
                },
            }
        }
    };
    let ended = tokio::select! {
        ended = hearing => ended,
        ended = telling => ended,
        never = answer_for_page(account, &conn, person) => never,
        never = ask_for_page(account, &conn, person, offered.subscribe()) => never,
    };
    // However it closed, they were online until then.
    if conn.close_reason().is_some() {
        return Ok(());
    }
    ended
}

/// Send our page to a friend whenever they ask.
async fn answer_for_page<T>(account: &Account, conn: &Connection, person: PersonId) -> T {
    let known = account.known();
    while let Ok((mut send, _)) = conn.accept_bi().await {
        let shown = known.borrow().as_ref().is_some_and(|k| {
            let friend = k.friends.get(person);
            k.page.shown && friend.is_some_and(|f| f.list.contains(conn.remote_id()))
        });
        let Some(page) = account.page_to_show().filter(|_| shown) else {
            continue;
        };
        let sent = async {
            write(&mut send, &page).await?;
            send.finish()?;
            anyhow::Ok(())
        };
        match timeout(PAGE, sent).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => log::debug!("sending a friend our page: {e:#}"),
            Err(_) => log::debug!("sending a friend our page took too long"),
        }
    }
    // The rest notices that it's closed.
    std::future::pending().await
}

/// Ask for a friend's page whenever they offer a newer one.
async fn ask_for_page<T>(
    account: &Account,
    conn: &Connection,
    person: PersonId,
    mut offered: watch::Receiver<Option<Offered>>,
) -> T {
    loop {
        let offer = offered.borrow_and_update().clone();
        if let Some(offer) = offer.filter(|o| account.wants_page(person, o)) {
            let asked = async {
                if !offer.shown {
                    let (stamp, profile) = (offer.stamp, None);
                    return Ok(Edition { stamp, profile });
                }
                let (mut send, mut recv) = conn.open_bi().await?;
                // They hear of a stream once there's something in it.
                send.write_all(&[0]).await?;
                send.finish()?;
                read::<Edition>(&mut recv).await
            };
            let kept = match timeout(PAGE, asked).await {
                Ok(copy) => copy.and_then(|c| account.keep_page(person, c)),
                Err(e) => Err(e.into()),
            };
            if let Err(e) = kept {
                log::debug!("a friend's page: {e:#}");
            }
        }
        if offered.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn say(conn: &Connection, message: &Message) -> Result<()> {
    let mut send = conn.open_uni().await?;
    write(&mut send, message).await?;
    send.finish()?;
    // Each has a stream to itself, so wait, or a later one could overtake it.
    send.stopped().await?;
    Ok(())
}

/// Say who we are, if that isn't what we last `said`.
async fn greet(conn: &Connection, known: Option<Known>, said: &mut Option<Card>) -> Result<()> {
    let known = known.context("nobody any more")?;
    let on_list = |id: &DeviceId| known.list.contains(*id);
    let mut wakes = known.friends.wakes;
    wakes.retain(|id, _| on_list(id));
    let now = Card {
        listed: Some(known.friends.listed),
        named: known.friends.me,
        list: known.list,
        wakes,
        page: Some(known.page),
        top: known.top,
    };
    if said.as_ref() != Some(&now) {
        say(conn, &Message::Greeting(Box::new(now.clone()))).await?;
        *said = Some(now);
    }
    Ok(())
}

/// The first thing they say. An error if they aren't a friend.
async fn meet(
    account: &Account,
    conn: &Connection,
    offered: &watch::Sender<Option<Offered>>,
) -> Result<PersonId> {
    let mut recv = conn.accept_uni().await?;
    let Message::Greeting(card) = read(&mut recv).await? else {
        bail!("they didn't say who they are");
    };
    known_as(account, conn, &card, offered)
}

fn known_as(
    account: &Account,
    conn: &Connection,
    card: &Card,
    offered: &watch::Sender<Option<Offered>>,
) -> Result<PersonId> {
    let person = account.heard_from_friend(conn.remote_id(), card);
    if person.is_none() {
        conn.close(0u32.into(), b"");
    } else {
        offered.send_replace(card.page.clone());
    }
    person.context("not a friend's device")
}

/// The next thing a friend says.
async fn hear(
    account: &Account,
    conn: &Connection,
    offered: &watch::Sender<Option<Offered>>,
) -> Result<()> {
    let mut recv = conn.accept_uni().await?;
    let from = conn.remote_id();
    match read(&mut recv).await? {
        Message::Greeting(card) => {
            known_as(account, conn, &card, offered)?;
        }
        Message::Ring { call, code } => account.rung(from, call, code),
        Message::StopRinging { call } => account.stopped_ringing(from, &call),
        Message::Answer { call, guest } => account.heard_answer(from, &call, guest),
    }
    Ok(())
}
