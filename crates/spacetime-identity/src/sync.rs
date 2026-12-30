//! One person's devices telling each other about changes to their list.
//!
//! Each is reachable under its own key while Spacetime is open. When its list
//! changes, when it starts, and every so often in case it was missed, a device
//! dials the others. They swap lists, and combine them. What one learns it passes on
//! in the same way, until none has anything new to say.
//!
//! Connecting proves which device each is. What a device is told depends on
//! whether it's on the list, see [`DeviceList::for_device`], and so does whether
//! it's believed, see [`Account::hear`].

use crate::account::{Account, Known};
use crate::list::{DeviceId, DeviceList};
use anyhow::{Context, Result, ensure};
use iroh::endpoint::{Incoming, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::bind_relayed;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

const ALPN: &[u8] = b"spacetime/devices/1";
/// How soon to try again when some device couldn't be reached, the last of them
/// from then on. It may be starting up at this very moment. If it's closed, it
/// dials the others itself once it's back.
#[cfg(not(test))]
const AGAIN: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
];
#[cfg(test)]
const AGAIN: [Duration; 1] = [Duration::from_millis(200)];
/// For the whole exchange, most of which is finding the other device.
const EXCHANGE: Duration = Duration::from_secs(30);
/// Before trying to get on the network again.
const OFFLINE: Duration = Duration::from_secs(20);
const MAX_LIST: usize = 1024 * 1024;
/// Far more than anyone's own devices would.
const MAX_AT_ONCE: usize = 8;

/// `None` if there's nothing for the other to know.
#[derive(Serialize, Deserialize)]
struct Told(Option<DeviceList>);

pub(crate) async fn run(account: &Account, local: bool) {
    let mut known = account.known();
    // Removed while this was open, or left behind by a recovery, so they may not
    // know it.
    let mut left = BTreeSet::new();
    let mut before: Option<Known> = None;
    loop {
        // Only a device that is on its own list has anything to say or hear.
        let Ok(Some(me)) = known
            .wait_for(|k| is_current(k.as_ref()))
            .await
            .map(|k| k.clone())
        else {
            return;
        };
        // From here on, so that nobody who leaves while this connects is missed.
        before.get_or_insert_with(|| me.clone());
        let bound = bind_relayed(me.key.clone(), vec![ALPN.to_vec()], local).await;
        let endpoint = match bound {
            Ok(endpoint) => endpoint,
            Err(e) => {
                log::warn!("telling your other devices: {e:#}");
                tokio::time::sleep(OFFLINE).await;
                continue;
            }
        };
        #[cfg(test)]
        tests::reachable(&endpoint).await;
        let answering = tokio::spawn(answer(account.clone(), endpoint.clone()));

        let mut tries = 0;
        loop {
            let now = known.borrow_and_update().clone();
            let Some(now) = now.filter(|n| n.key.public() == me.key.public()) else {
                break;
            };
            if let Some(before) = &before {
                note_departures(&before.list, &now.list, &mut left);
            }
            before = Some(now.clone());
            if !now.list.contains(me.key.public()) {
                break;
            }
            let reached_all = tokio::select! {
                all = tell(account, &endpoint, &now, &mut left) => all,
                // With something newer to tell.
                changed = known.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    tries = 0;
                    continue;
                }
            };
            // Again on a change, or after a while.
            let last = AGAIN.len() - 1;
            let wait = AGAIN[if reached_all { last } else { tries.min(last) }];
            match timeout(wait, known.changed()).await {
                Ok(Ok(())) => tries = 0,
                Ok(Err(_)) => break,
                Err(_) => tries += 1,
            }
        }
        answering.abort();
        endpoint.close().await;
    }
}

fn is_current(known: Option<&Known>) -> bool {
    known.is_some_and(|k| k.list.contains(k.key.public()))
}

fn note_departures(before: &DeviceList, now: &DeviceList, left: &mut BTreeSet<DeviceId>) {
    if before.person() != now.person() {
        left.clear();
        return;
    }
    let gone = before.devices().into_iter().map(|d| d.id);
    left.extend(gone.filter(|id| !now.contains(*id)));
}

/// Swap lists with every other device, all at once. True if all could be reached.
async fn tell(
    account: &Account,
    endpoint: &Endpoint,
    now: &Known,
    left: &mut BTreeSet<DeviceId>,
) -> bool {
    let mut reached_all = true;
    let others = now.list.devices().into_iter().map(|d| d.id);
    let everyone: BTreeSet<_> = others.chain(left.iter().copied()).collect();
    let mut asked = JoinSet::new();
    for id in everyone.into_iter().filter(|id| *id != endpoint.id()) {
        // One of ours from before a recovery isn't on this list at all.
        let list = now.list.for_device(id);
        let list = list.unwrap_or_else(|| now.list.only_start());
        let (account, endpoint) = (account.clone(), endpoint.clone());
        asked.spawn(async move {
            let swapped = timeout(EXCHANGE, dial(&account, &endpoint, id, list)).await;
            (id, swapped.unwrap_or_else(|e| Err(e.into())))
        });
    }
    while let Some(done) = asked.join_next().await {
        match done {
            Ok((id, Ok(()))) => {
                left.remove(&id);
            }
            // Most likely it isn't open.
            Ok((id, Err(e))) => {
                reached_all = false;
                log::debug!("telling {}: {e:#}", id.fmt_short());
            }
            Err(e) => {
                reached_all = false;
                log::debug!("telling a device: {e}");
            }
        }
    }
    reached_all
}

async fn dial(
    account: &Account,
    endpoint: &Endpoint,
    id: DeviceId,
    list: DeviceList,
) -> Result<()> {
    #[cfg(not(test))]
    let addr = EndpointAddr::new(id);
    #[cfg(test)]
    let addr: EndpointAddr = tests::find(id).context("not open")?;
    let conn = endpoint.connect(addr, ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write(&mut send, &Told(Some(list))).await?;
    let Told(theirs) = read(&mut recv).await?;
    conn.close(0u32.into(), b"");
    if let Some(theirs) = theirs {
        account.hear(id, &theirs).await;
    }
    Ok(())
}

async fn answer(account: Account, endpoint: Endpoint) {
    let room = Arc::new(Semaphore::new(MAX_AT_ONCE));
    // Stops with this.
    let mut answering = JoinSet::new();
    while let Some(incoming) = endpoint.accept().await {
        while answering.try_join_next().is_some() {}
        let Ok(place) = room.clone().try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let account = account.clone();
        answering.spawn(async move {
            let _place = place;
            match timeout(EXCHANGE, answer_one(&account, incoming)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::debug!("hearing from a device: {e:#}"),
                Err(_) => log::debug!("a device went quiet"),
            }
        });
    }
}

async fn answer_one(account: &Account, incoming: Incoming) -> Result<()> {
    let conn = incoming.await?;
    let from = conn.remote_id();
    let (mut send, mut recv) = conn.accept_bi().await?;
    let Told(theirs) = read(&mut recv).await?;
    let theirs = theirs.context("it said nothing")?;
    let ours = account.hear(from, &theirs).await;
    let ours = ours.and_then(|ours| {
        let told = ours.list.for_device(from);
        // It was on an older list, and has missed a recovery.
        let missed = || theirs.contains(from) && ours.list.supersedes(&theirs);
        told.or_else(|| missed().then(|| ours.list.only_start()))
    });
    write(&mut send, &Told(ours)).await?;
    send.finish()?;
    // The other closes once it has read it.
    conn.closed().await;
    Ok(())
}

async fn write(send: &mut SendStream, told: &Told) -> Result<()> {
    let json = serde_json::to_vec(told)?;
    ensure!(json.len() <= MAX_LIST, "too much to send");
    let len = (json.len() as u32).to_be_bytes();
    send.write_all(&[&len[..], &json].concat()).await?;
    Ok(())
}

async fn read(recv: &mut RecvStream) -> Result<Told> {
    let mut len = [0; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= MAX_LIST, "{len}-byte list");
    let mut json = vec![0; len];
    recv.read_exact(&mut json).await?;
    Ok(serde_json::from_slice(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountView, Identity, RecoveryWords};
    use iroh::SecretKey;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;
    use tempfile::{TempDir, tempdir};
    use tokio::task::JoinHandle;

    /// Stands in for looking devices up on the network.
    static OPEN: Mutex<Option<HashMap<DeviceId, EndpointAddr>>> = Mutex::new(None);

    pub async fn reachable(endpoint: &Endpoint) {
        let addr = spacetime_wormhole::dialable(endpoint, true).await.unwrap();
        let mut open = OPEN.lock().unwrap();
        open.get_or_insert_default().insert(endpoint.id(), addr);
    }

    pub fn find(id: DeviceId) -> Option<EndpointAddr> {
        OPEN.lock().unwrap().as_ref()?.get(&id).cloned()
    }

    /// Spacetime, open on a device until this is dropped.
    struct App(Account, JoinHandle<()>);

    impl App {
        fn open(dir: &Path) -> Self {
            let account = Account::open(dir.into(), true);
            let running = account.clone();
            Self(
                account,
                tokio::spawn(async move { running.keep_in_step().await }),
            )
        }

        async fn until(&self, want: impl Fn(&AccountView) -> bool) {
            let mut views = self.0.watch();
            let found = timeout(Duration::from_secs(20), views.wait_for(|v| want(v))).await;
            assert!(found.is_ok(), "never came to that: {:?}", self.0.view());
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            self.1.abort();
        }
    }

    /// Devices of one person that all know each other, and the words.
    fn devices(names: &[&str]) -> (Vec<(TempDir, DeviceId)>, RecoveryWords) {
        let dirs: Vec<_> = names.iter().map(|_| tempdir().unwrap()).collect();
        let (mut first, words) = Identity::create(dirs[0].path(), names[0]).unwrap();
        let keys: Vec<_> = names[1..].iter().map(|_| SecretKey::generate()).collect();
        for (key, name) in keys.iter().zip(&names[1..]) {
            first.add(key.public(), name).unwrap();
        }
        let mut ids = vec![first.device()];
        for (key, dir) in keys.into_iter().zip(&dirs[1..]) {
            ids.push(key.public());
            Identity::join(dir.path(), key, first.list().clone()).unwrap();
        }
        (dirs.into_iter().zip(ids).collect(), words)
    }

    #[tokio::test]
    async fn everyone_open_hears_of_a_removal_and_the_rest_do_later() {
        let (d, _) = devices(&["laptop", "phone", "tablet", "desktop"]);
        let laptop = App::open(d[0].0.path());
        let phone = App::open(d[1].0.path());
        let tablet = App::open(d[2].0.path());
        laptop.0.remove(&d[1].1.to_string()).await.unwrap();
        tablet.until(|v| v.devices.len() == 3).await;
        phone.until(|v| !v.current).await;

        // From the tablet alone, with the one it was done on closed.
        drop(laptop);
        let desktop = App::open(d[3].0.path());
        desktop.until(|v| v.devices.len() == 3 && v.current).await;
        let kept = Identity::load(d[3].0.path()).unwrap().unwrap();
        assert!(!kept.list().contains(d[1].1));
    }

    #[tokio::test]
    async fn a_device_that_was_closed_learns_that_it_was_removed() {
        let (d, _) = devices(&["laptop", "phone"]);
        let laptop = App::open(d[0].0.path());
        laptop.0.remove(&d[1].1.to_string()).await.unwrap();
        let phone = App::open(d[1].0.path());
        phone.until(|v| !v.current).await;
        assert!(laptop.0.view().current);
    }

    #[tokio::test]
    async fn a_removed_device_cannot_remove_others_that_know() {
        let (d, _) = devices(&["laptop", "phone", "tablet"]);
        let mut thief = Identity::load(d[1].0.path()).unwrap().unwrap();
        let account = Account::open(d[0].0.path().into(), true);
        account.remove(&d[1].1.to_string()).await.unwrap();
        thief.remove(d[0].1).unwrap();
        thief.remove(d[2].1).unwrap();
        let heard = account.hear(d[1].1, thief.list()).await.unwrap();
        assert_eq!(heard.list.devices().len(), 2);
        assert!(heard.list.contains(d[0].1) && heard.list.contains(d[2].1));
        let told = heard.list.for_device(d[1].1).unwrap();
        assert!(!told.contains(d[1].1));
    }

    #[tokio::test]
    async fn a_recovery_reaches_devices_known_from_before_it() {
        let (d, words) = devices(&["laptop", "phone"]);
        let laptop = App::open(d[0].0.path());
        let phone = App::open(d[1].0.path());
        // Long enough to have started.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let words = words.words().collect::<Vec<_>>().join(" ");
        laptop.0.become_person(&words, "laptop").await.unwrap();
        phone.until(|v| !v.current).await;
        laptop.until(|v| v.current && v.devices.len() == 1).await;
        // Strangers hear nothing, whoever they say they are.
        let (other, _) = devices(&["other"]);
        let other = Identity::load(other[0].0.path()).unwrap().unwrap();
        let heard = laptop.0.hear(other.device(), other.list()).await;
        assert!(heard.is_none());
    }
}
