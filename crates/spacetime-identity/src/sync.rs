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
use crate::friends::Friends;
use crate::list::{DeviceId, DeviceList};
use crate::online;
use crate::profile::{Edition, Offered};
use anyhow::{Context, Result, ensure};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use spacetime_wormhole::{Servers, bind_relayed};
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
pub(crate) const AGAIN: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
];
#[cfg(test)]
pub(crate) const AGAIN: [Duration; 1] = [Duration::from_millis(200)];
/// For the whole exchange, most of which is finding the other device.
pub(crate) const EXCHANGE: Duration = Duration::from_secs(30);
/// Before trying to get on the network again.
const OFFLINE: Duration = Duration::from_secs(20);
const MAX_MESSAGE: usize = 8 * 1024 * 1024;
/// Others who may be connected, which friends are for as long as they're open.
const MAX_AT_ONCE: usize = 256;

#[derive(Serialize, Deserialize)]
struct Told {
    /// `None` if there's nothing for the other to know.
    list: Option<DeviceList>,
    /// Only for devices that are on it.
    friends: Option<Friends>,
    /// This person's page. Also only for those, and versions without one don't say.
    #[serde(default)]
    page: Option<Offered>,
}

pub(crate) async fn run(account: &Account, local: bool) {
    let mut known = account.known();
    // Removed while this was open, or left behind by a recovery, so they may not
    // know it.
    let mut left = BTreeSet::new();
    let mut before: Option<Known> = None;
    let mut servers = Servers::watch();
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
        servers.mark_unchanged();
        let bound = bind_relayed(
            me.key.clone(),
            vec![ALPN.to_vec(), online::ALPN.to_vec()],
            local,
        )
        .await;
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
        account.set_endpoint(&endpoint);
        // Both stop with this, along with every connection they have.
        let mut answering = JoinSet::new();
        answering.spawn(answer(account.clone(), endpoint.clone()));
        answering.spawn(online::run(account.clone(), endpoint.clone()));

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
                // On the network again, by way of the new ones.
                Ok(()) = servers.changed() => break,
            };
            // Again on a change, or after a while.
            let last = AGAIN.len() - 1;
            let wait = AGAIN[if reached_all { last } else { tries.min(last) }];
            tokio::select! {
                changed = timeout(wait, known.changed()) => match changed {
                    Ok(Ok(())) => tries = 0,
                    Ok(Err(_)) => break,
                    Err(_) => tries += 1,
                },
                Ok(()) = servers.changed() => break,
            }
        }
        answering.shutdown().await;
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
        let on_list = now.list.contains(id);
        let told = Told {
            list: Some(list),
            friends: on_list.then(|| now.friends.clone()),
            page: on_list.then(|| now.page.clone()),
        };
        let (account, endpoint) = (account.clone(), endpoint.clone());
        asked.spawn(async move {
            let ours = told.page.clone();
            let swapped = timeout(EXCHANGE, dial(&account, &endpoint, id, told)).await;
            let done = match swapped {
                Ok(Ok((conn, theirs))) => {
                    let pages = swap_pages(&account, &conn, ours, theirs);
                    let pages = timeout(online::PAGE, pages).await;
                    conn.close(0u32.into(), b"");
                    pages.unwrap_or_else(|e| Err(e.into()))
                }
                Ok(Err(e)) => Err(e),
                Err(e) => Err(e.into()),
            };
            (id, done)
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

/// Where to dial a device.
#[cfg(not(test))]
pub(crate) fn address(id: DeviceId) -> EndpointAddr {
    EndpointAddr::new(id)
}

#[cfg(test)]
pub(crate) fn address(id: DeviceId) -> EndpointAddr {
    tests::find(id).unwrap_or_else(|| EndpointAddr::new(id))
}

/// Whether what `from` says about our page is to be believed.
fn is_ours(account: &Account, from: DeviceId) -> bool {
    let known = account.known();
    let known = known.borrow();
    known.as_ref().is_some_and(|k| k.list.contains(from))
}

/// Give another of our devices the page if ours is newer, or get theirs.
async fn swap_pages(
    account: &Account,
    conn: &Connection,
    ours: Option<Offered>,
    theirs: Option<Offered>,
) -> Result<()> {
    let (Some(ours), Some(theirs)) = (ours, theirs) else {
        return Ok(());
    };
    if ours.stamp == theirs.stamp || !is_ours(account, conn.remote_id()) {
        return Ok(());
    }
    let (mut send, mut recv) = conn.open_bi().await?;
    let newer = ours.stamp > theirs.stamp;
    let copy = account.page_to_send().filter(|_| newer);
    write(&mut send, &copy.unwrap_or_default()).await?;
    send.finish()?;
    account.merge_page(read(&mut recv).await?)
}

/// The other end of [`swap_pages`], which only the one who dialed begins.
async fn answer_with_page(account: &Account, conn: &Connection) -> Result<()> {
    let Ok((mut send, mut recv)) = conn.accept_bi().await else {
        // It had nothing to say about them.
        return Ok(());
    };
    ensure!(is_ours(account, conn.remote_id()), "it isn't ours");
    let theirs: Edition = read(&mut recv).await?;
    let wants = theirs.profile.is_none();
    account.merge_page(theirs)?;
    let copy = account.page_to_send().filter(|_| wants);
    write(&mut send, &copy.unwrap_or_default()).await?;
    send.finish()?;
    // The other closes once it has read it.
    conn.closed().await;
    Ok(())
}

/// Swap all but pages. Returns what the other says it has of those.
async fn dial(
    account: &Account,
    endpoint: &Endpoint,
    id: DeviceId,
    told: Told,
) -> Result<(Connection, Option<Offered>)> {
    let conn = endpoint.connect(address(id), ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write(&mut send, &told).await?;
    let theirs: Told = read(&mut recv).await?;
    if let Some(list) = &theirs.list {
        account.hear(id, list, theirs.friends.as_ref()).await;
    }
    Ok((conn, theirs.page))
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
            let conn = timeout(EXCHANGE, incoming).await;
            let Ok(Ok(conn)) = conn else {
                return;
            };
            let heard = if conn.alpn() == online::ALPN {
                online::hold(&account, conn, false).await
            } else {
                match timeout(EXCHANGE, answer_one(&account, &conn)).await {
                    Ok(Ok(())) => {
                        let pages = answer_with_page(&account, &conn);
                        let pages = timeout(online::PAGE, pages).await;
                        pages.unwrap_or_else(|e| Err(e.into()))
                    }
                    Ok(Err(e)) => Err(e),
                    Err(e) => Err(e.into()),
                }
            };
            if let Err(e) = heard {
                log::debug!("hearing from a device: {e:#}");
            }
        });
    }
}

async fn answer_one(account: &Account, conn: &Connection) -> Result<()> {
    let from = conn.remote_id();
    let (mut send, mut recv) = conn.accept_bi().await?;
    let Told { list, friends, .. } = read(&mut recv).await?;
    let theirs = list.context("it said nothing")?;
    let ours = account.hear(from, &theirs, friends.as_ref()).await;
    let on_list = ours.as_ref().filter(|o| o.list.contains(from));
    let friends = on_list.map(|o| o.friends.clone());
    let page = on_list.map(|o| o.page.clone());
    let list = ours.and_then(|ours| {
        let told = ours.list.for_device(from);
        // It was on an older list, and has missed a recovery.
        let missed = || theirs.contains(from) && ours.list.supersedes(&theirs);
        told.or_else(|| missed().then(|| ours.list.only_start()))
    });
    write(
        &mut send,
        &Told {
            list,
            friends,
            page,
        },
    )
    .await?;
    send.finish()?;
    Ok(())
}

pub(crate) async fn write(send: &mut SendStream, message: &impl Serialize) -> Result<()> {
    let json = serde_json::to_vec(message)?;
    ensure!(json.len() <= MAX_MESSAGE, "too much to send");
    let len = (json.len() as u32).to_be_bytes();
    send.write_all(&[&len[..], &json].concat()).await?;
    Ok(())
}

pub(crate) async fn read<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T> {
    let mut len = [0; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= MAX_MESSAGE, "{len}-byte message");
    let mut json = vec![0; len];
    recv.read_exact(&mut json).await?;
    Ok(serde_json::from_slice(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friends::{Friend, Named};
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
        let heard = account.hear(d[1].1, thief.list(), None).await.unwrap();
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
        laptop
            .0
            .become_person(&words, "laptop", true)
            .await
            .unwrap();
        phone.until(|v| !v.current).await;
        laptop.until(|v| v.current && v.devices.len() == 1).await;
        // Strangers hear nothing, whoever they say they are.
        let (other, _) = devices(&["other"]);
        let other = Identity::load(other[0].0.path()).unwrap().unwrap();
        let heard = laptop.0.hear(other.device(), other.list(), None).await;
        assert!(heard.is_none());
    }

    /// Make the people whose devices these are friends, as each first has it.
    fn befriend(a: &Path, b: &Path) {
        let [x, y] = [a, b].map(|dir| Identity::load(dir).unwrap().unwrap());
        for (dir, me, them) in [(a, &x, &y), (b, &y, &x)] {
            let mut friends = Friends::load(dir, me.person()).unwrap();
            let named = Named::new(&them.devices()[0].name);
            friends
                .add(Friend::new(named, them.list().clone()))
                .unwrap();
            friends.save(dir).unwrap();
        }
    }

    fn online(view: &AccountView) -> bool {
        view.friends.iter().any(|f| f.online)
    }

    #[tokio::test]
    async fn friends_are_online_while_any_device_is_open() {
        let (z, _) = devices(&["laptop", "phone"]);
        let (a, _) = devices(&["ana"]);
        befriend(z[0].0.path(), a[0].0.path());
        let ana = App::open(a[0].0.path());
        let laptop = App::open(z[0].0.path());
        tokio::join!(ana.until(online), laptop.until(online));

        // The phone hears of her from the laptop, and she of the phone.
        let phone = App::open(z[1].0.path());
        phone.until(online).await;
        laptop.0.close().await;
        drop(laptop);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(online(&ana.0.view()));
        phone.0.close().await;
        drop(phone);
        ana.until(|v| !online(v)).await;
    }

    #[tokio::test]
    async fn a_removed_device_or_former_friend_is_not_online() {
        let (z, _) = devices(&["laptop", "phone"]);
        let (a, _) = devices(&["ana"]);
        befriend(z[0].0.path(), a[0].0.path());
        let ana = App::open(a[0].0.path());
        let laptop = App::open(z[0].0.path());
        let phone = App::open(z[1].0.path());
        tokio::join!(ana.until(online), laptop.until(online), phone.until(online));

        laptop.0.remove(&z[1].1.to_string()).await.unwrap();
        phone.until(|v| !v.current && !online(v)).await;
        let mut known = ana.0.known();
        let heard = known.wait_for(|k| {
            let friends = &k.as_ref().unwrap().friends;
            friends.iter().all(|f| !f.list.contains(z[1].1))
        });
        timeout(Duration::from_secs(20), heard)
            .await
            .unwrap()
            .unwrap();
        assert!(online(&ana.0.view()));

        let person = laptop.0.view().friends[0].person.clone();
        laptop.0.unfriend(&person).unwrap();
        ana.until(|v| v.friends.len() == 1 && !online(v)).await;
        assert!(laptop.0.view().friends.is_empty());
    }

    fn saying(status: &str) -> crate::Profile {
        crate::Profile {
            status: status.into(),
            ..Default::default()
        }
    }

    /// The status on the only friend's page.
    fn sees(app: &App) -> Option<String> {
        let friend = app.0.view().friends.first()?.person.clone();
        app.0.page_of(&friend).ok().map(|p| p.profile.status)
    }

    /// The names on the Top 8 of the friend called `who`.
    fn top(app: &App, who: &str) -> Option<Vec<String>> {
        let friends = app.0.view().friends;
        let friend = friends.into_iter().find(|f| f.name == who)?;
        let page = app.0.page_of(&friend.person).ok()?;
        Some(page.top8.into_iter().map(|t| t.name).collect())
    }

    #[tokio::test]
    async fn a_top_8_shows_only_those_who_may_be_on_it() {
        let person = |name| devices(&[name]).0.remove(0).0;
        let [zach, ana, ben, cleo] = ["zach", "ana", "ben", "cleo"].map(person);
        for friend in [&ana, &ben, &cleo] {
            befriend(zach.path(), friend.path());
        }
        befriend(ana.path(), ben.path());
        let (zach, ana, ben) = (
            App::open(zach.path()),
            App::open(ana.path()),
            App::open(ben.path()),
        );
        let may = |v: &AccountView| v.friends.iter().filter(|f| f.listed == Some(true)).count();
        zach.until(|v| may(v) == 2).await;
        let id = |app: &App, name: &str| {
            let friends = app.0.view().friends;
            friends.into_iter().find(|f| f.name == name).unwrap().person
        };
        let ids = ["cleo", "ben", "ana"].map(|n| id(&zach, n).parse::<DeviceId>().unwrap());
        let mut page = saying("hi");
        page.top = ids.map(crate::PersonId).to_vec();
        zach.0.set_page(page.clone()).unwrap();

        // Cleo's version has yet to say that she may be on it.
        let names = |app: &App| top(app, "zach").unwrap_or_default();
        ana.until(|_| names(&ana) == ["ben", "ana"]).await;
        let shown = ana.0.page_of(&id(&ana, "zach")).unwrap();
        // Who's who stays between us.
        assert!(shown.profile.top.is_empty());
        let sent = serde_json::to_string(&zach.0.page_to_show().unwrap()).unwrap();
        assert!(ids.iter().all(|id| !sent.contains(&id.to_string())));

        // Ana knows Ben, so she can go on to his page once there is one.
        assert_eq!(shown.top8[0].person, None);
        ben.0.set_page(saying("ben")).unwrap();
        let on = |app: &App| app.0.page_of(&id(app, "zach")).unwrap().top8;
        ana.until(|_| on(&ana)[0].person == Some(id(&ana, "ben")))
            .await;

        ben.0.set_listed(false).unwrap();
        ana.until(|_| names(&ana) == ["ana"]).await;
        zach.until(|v| v.friends.iter().any(|f| f.listed == Some(false)))
            .await;
        ben.0.set_listed(true).unwrap();
        ana.until(|_| names(&ana).len() == 2).await;
        zach.0.unfriend(&ids[1].to_string()).unwrap();
        ana.until(|_| names(&ana) == ["ana"]).await;

        page.top_shown_to = crate::profile::Audience::Me;
        zach.0.set_page(page).unwrap();
        ana.until(|_| top(&ana, "zach") == Some(vec![])).await;
    }

    #[tokio::test]
    async fn a_page_reaches_friends_and_our_other_devices() {
        let (z, _) = devices(&["laptop", "phone"]);
        let (a, _) = devices(&["ana"]);
        befriend(z[0].0.path(), a[0].0.path());
        let ana = App::open(a[0].0.path());
        let laptop = App::open(z[0].0.path());
        // As big as they come.
        let mut page = saying("hello");
        page.page = "<p>\"é\"</p>".repeat(150_000);
        laptop.0.set_page(page.clone()).unwrap();
        let has_page = |v: &AccountView| v.friends.iter().any(|f| f.page.is_some());
        ana.until(has_page).await;
        assert_eq!(sees(&ana).as_deref(), Some("hello"));
        let friend = ana.0.view().friends[0].person.clone();
        assert_eq!(ana.0.page_of(&friend).unwrap().profile, page);
        assert!(!has_page(&laptop.0.view()));

        let phone = App::open(z[1].0.path());
        let first = laptop.0.view().page;
        phone.until(|v| v.page == first).await;
        // Changed on the phone, with the laptop closed.
        laptop.0.close().await;
        drop(laptop);
        phone.0.set_page(saying("from my phone")).unwrap();
        let second = phone.0.view().page;
        ana.until(|v| v.friends[0].page.as_ref() == Some(&second))
            .await;
        assert_eq!(sees(&ana).as_deref(), Some("from my phone"));
        // It hears of that once it's back.
        let laptop = App::open(z[0].0.path());
        laptop.until(|v| v.page == second).await;

        // Only for ourselves again, and then not friends at all.
        let mut hidden = saying("just me");
        hidden.shown_to = crate::profile::Audience::Me;
        laptop.0.set_page(hidden).unwrap();
        ana.until(|v| v.friends[0].page.is_none()).await;
        assert_eq!(sees(&ana), None);
        phone.until(|v| v.page == laptop.0.view().page).await;
        laptop.0.set_page(saying("back")).unwrap();
        ana.until(has_page).await;
        ana.0.unfriend(&friend).unwrap();
        assert!(ana.0.page_of(&friend).is_err());
        let left = a[0].0.path().join("profiles");
        assert!(!left.join(format!("{friend}.json")).exists());
    }

    #[tokio::test]
    async fn a_call_rings_everywhere_until_someone_answers() {
        let (z, _) = devices(&["laptop", "phone"]);
        let (a, _) = devices(&["ana"]);
        befriend(z[0].0.path(), a[0].0.path());
        let ana = App::open(a[0].0.path());
        let laptop = App::open(z[0].0.path());
        let zach = laptop.0.view().person.unwrap();
        assert!(ana.0.call(&zach, "code").is_err());
        let phone = App::open(z[1].0.path());
        tokio::join!(ana.until(online), laptop.until(online), phone.until(online));
        let mut coming = ana.0.coming();

        let rings = |v: &AccountView| v.ringing.len() == 1;
        let quiet = |v: &AccountView| v.ringing.is_empty();
        ana.0.call(&zach, "the code").unwrap();
        tokio::join!(laptop.until(rings), phone.until(rings));
        let call = phone.0.view().ringing[0].call.clone();
        assert_eq!(phone.0.code_of(&call).unwrap(), "the code");
        phone.0.answer_call(&call, Some("guest".into()));
        let guest = timeout(Duration::from_secs(20), coming.recv()).await;
        assert_eq!(guest.unwrap().unwrap(), "guest");
        tokio::join!(laptop.until(quiet), phone.until(quiet));
        assert_eq!(ana.0.view().calling, None);
        // Too late.
        assert!(laptop.0.code_of(&call).is_err());

        ana.0.call(&zach, "again").unwrap();
        laptop.until(rings).await;
        let call = laptop.0.view().ringing[0].call.clone();
        laptop.0.answer_call(&call, None);
        let declined = |v: &AccountView| {
            let state = v.calling.as_ref().map(|c| c.state);
            state == Some(crate::CallState::Declined)
        };
        ana.until(declined).await;
        phone.until(quiet).await;

        // Giving up, and then going away altogether.
        ana.0.call(&zach, "once more").unwrap();
        tokio::join!(laptop.until(rings), phone.until(rings));
        ana.0.hang_up();
        tokio::join!(laptop.until(quiet), phone.until(quiet));
        ana.0.call(&zach, "last").unwrap();
        laptop.until(rings).await;
        ana.0.close().await;
        drop(ana);
        laptop.until(quiet).await;
        assert!(coming.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_closed_phone_is_rung_and_then_hears_the_rest() {
        let (z, _) = devices(&["phone"]);
        let (a, _) = devices(&["ana"]);
        befriend(z[0].0.path(), a[0].0.path());
        let ana = App::open(a[0].0.path());
        let phone = App::open(z[0].0.path());
        let zach = phone.0.view().person.unwrap();
        let address = crate::Address::Google("token".into());
        phone.0.set_address(Some(address.clone())).unwrap();
        ana.until(|v| online(v) && v.friends[0].rings).await;
        phone.0.close().await;
        drop(phone);
        ana.until(|v| !online(v)).await;

        let mut pushes = ana.0.pushes();
        let mut next = async || {
            let push = timeout(Duration::from_secs(5), pushes.recv()).await;
            push.unwrap().unwrap()
        };
        ana.0.call(&zach, "the code").unwrap();
        let push = next().await;
        assert_eq!(push.to, address);
        let rung = crate::read_ring(z[0].0.path(), &push.ring).unwrap();
        assert_eq!((rung.name.as_str(), rung.stop), ("ana", false));

        // Opened to answer, it hears of the same call from her.
        let phone = App::open(z[0].0.path());
        phone.until(|v| v.ringing.len() == 1).await;
        assert_eq!(phone.0.view().ringing[0].call, rung.call);
        assert_eq!(phone.0.code_of(&rung.call).unwrap(), "the code");
        phone.0.answer_call(&rung.call, Some("guest".into()));
        ana.until(|v| v.calling.is_none()).await;
        let stop = crate::read_ring(z[0].0.path(), &next().await.ring).unwrap();
        assert!(stop.stop && stop.call == rung.call);
    }
}
