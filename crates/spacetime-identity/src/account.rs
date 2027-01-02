//! Who this device is, and linking another, as something for an interface to
//! show. Every change comes out as one whole [`AccountView`].

use crate::befriend::{self, Me, Offer};
use crate::friends::{Friend, Friends, Named};
use crate::handle::{self, AskView, Directory, HandleView, Reply, Talk};
use crate::identity::Identity;
use crate::knock::{self, Visit};
use crate::link::{Joining, LinkCode, Linking};
use crate::list::{DeviceId, DeviceList, PersonId};
use crate::online::Card;
use crate::profile::{Edition, Mine, Offered, Place, Profile, Shown, Theirs, Topped};
use crate::qr::{self, Drawing};
use crate::sync;
use crate::wake::{self, Address, Push, Wake};
use crate::words::RecoveryWords;
use anyhow::{Context, Result, ensure};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use serde::Serialize;
use spacetime_wormhole::Vouch;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use tokio::sync::{MutexGuard, broadcast, oneshot, watch};
use tokio::task::AbortHandle;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AccountView {
    /// Who this is, or `None` for nobody yet.
    pub person: Option<String>,
    /// Oldest first.
    pub devices: Vec<DeviceView>,
    /// False once another device has removed this one.
    pub current: bool,
    /// Why who this is can't be read. Nothing else works until it can.
    pub problem: Option<String>,
    /// Linking a device, or adding a friend. One at a time.
    pub linking: Option<LinkView>,
    /// By name.
    pub friends: Vec<FriendView>,
    /// Changes whenever this person's own page does.
    pub page: String,
    /// Whether this person may be on friends' Top 8s.
    pub listed: bool,
    /// What others can ask for this person by.
    pub handle: Option<HandleView>,
    /// Who would like to be friends, having asked by it.
    pub asks: Vec<AskView>,
    /// Handles we asked, and have yet to hear from. There may be nobody there.
    pub asked: Vec<String>,
    /// Who we're calling.
    pub calling: Option<CallingView>,
    /// Friends who are calling us.
    pub ringing: Vec<RingView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CallingView {
    pub person: String,
    pub name: String,
    pub state: CallState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    Ringing,
    Declined,
    Unanswered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RingView {
    pub call: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FriendView {
    pub person: String,
    pub name: String,
    /// Has Spacetime open on some device.
    pub online: bool,
    /// Has a phone that rings even while Spacetime is closed.
    pub rings: bool,
    /// There's a page of theirs to see, and this changes whenever it does.
    pub page: Option<String>,
    /// Whether they may be on our Top 8, or `None` if they've yet to say.
    pub listed: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub added_at_ms: u64,
    /// The one this is.
    pub this: bool,
}

/// How far linking has got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum LinkView {
    /// On the new device, for the other to find.
    Showing {
        code: String,
        qr: Drawing,
    },
    /// On the other.
    Finding,
    /// `name` is the new device's, on the other one.
    Comparing {
        digits: String,
        name: Option<String>,
    },
    /// Waiting for the other device's person to say the digits match.
    Finishing,
    Linked,
    /// Someone with our code would like to be friends.
    Asked {
        name: String,
    },
    /// Friends now.
    Added {
        name: String,
    },
    Failed {
        why: String,
    },
}

/// Linking as it happens.
struct Running {
    task: AbortHandle,
    /// Until the person has said whether the digits match.
    answer: Option<oneshot::Sender<bool>>,
}

struct Inner {
    dir: PathBuf,
    local: bool,
    /// Held while the new device's person makes up their mind, so never wait for
    /// it to show something: that's what `view` is for.
    identity: tokio::sync::Mutex<Option<Identity>>,
    /// Who is linking, numbered so that one that was stopped can't show anything.
    running: Mutex<(u64, Option<Running>)>,
    view: watch::Sender<AccountView>,
    /// For telling the others, whenever it changes.
    known: watch::Sender<Option<Known>>,
    /// Friends' devices that are connected, whose they are, and how many times.
    open: Mutex<HashMap<DeviceId, (PersonId, usize)>>,
    calling: watch::Sender<Option<Calling>>,
    /// Calls to us, and which device each comes from.
    ringing: Mutex<Vec<Ring>>,
    answers: broadcast::Sender<Answer>,
    /// Rings for phones, to be passed on.
    pushes: broadcast::Sender<Push>,
    /// Guests to let in, as they answered.
    coming: broadcast::Sender<String>,
    /// This person's own page. `None` for nobody.
    mine: Mutex<Option<Mine>>,
    /// Friends'.
    theirs: Mutex<Theirs>,
    /// Where handles are looked after.
    directory: Mutex<Option<Directory>>,
    /// One at a time, as each goes by what the last one left.
    talking: tokio::sync::Mutex<()>,
    /// To look again sooner.
    nudge: tokio::sync::Notify,
    /// The directory no longer takes our word for our handle.
    lost: AtomicBool,
    /// What other devices reach this one at.
    endpoint: Mutex<Option<Endpoint>>,
}

/// A call of ours.
#[derive(Clone, PartialEq)]
pub(crate) struct Calling {
    pub id: String,
    pub person: PersonId,
    /// Of the session to come to.
    pub code: String,
    pub state: CallState,
}

struct Ring {
    from: DeviceId,
    person: PersonId,
    call: String,
    code: String,
}

/// Our answer to a call.
#[derive(Clone)]
pub(crate) struct Answer {
    pub to: DeviceId,
    pub call: String,
    pub guest: Option<String>,
}

/// This device's key, and what it knows of the list and of friends.
#[derive(Clone)]
pub(crate) struct Known {
    pub key: SecretKey,
    pub list: DeviceList,
    pub friends: Friends,
    /// This person's page, for whoever wants it.
    pub page: Offered,
    /// Who friends see on it.
    pub top: Vec<Place>,
}

impl Known {
    fn of(identity: &Identity, friends: Friends, mine: Option<&Mine>) -> Self {
        Self {
            page: mine.map(Mine::offer).unwrap_or_default(),
            top: mine.map(|m| m.top(&friends)).unwrap_or_default(),
            friends,
            key: identity.key().clone(),
            list: identity.list().clone(),
        }
    }
}

#[derive(Clone)]
pub struct Account(Arc<Inner>);

impl Account {
    /// `dir` is where the identity is kept. `local` only reaches this machine.
    pub fn open(dir: PathBuf, local: bool) -> Self {
        let mut view = AccountView::default();
        let identity = Identity::load(&dir).unwrap_or_else(|e| {
            log::error!("{e:#}");
            view.problem = Some(format!("{e:#}"));
            None
        });
        let mine = identity.as_ref().map(|me| Mine::open(&dir, me.person()));
        let page = mine.as_ref().map(Mine::offer).unwrap_or_default();
        view.page = page.stamp.hash.clone();
        let known = identity.as_ref().and_then(|me| {
            let friends = Friends::load(&dir, me.person());
            let friends = friends.inspect_err(|e| view.problem = Some(format!("{e:#}")));
            Some(Known::of(me, friends.ok()?, mine.as_ref()))
        });
        if view.problem.is_none() {
            describe(&mut view, identity.as_ref());
        }
        let known = watch::Sender::new(known);
        let account = Self(Arc::new(Inner {
            open: Mutex::default(),
            calling: watch::Sender::new(None),
            ringing: Mutex::default(),
            answers: broadcast::Sender::new(16),
            pushes: broadcast::Sender::new(64),
            coming: broadcast::Sender::new(16),
            endpoint: Mutex::default(),
            directory: Mutex::default(),
            talking: Default::default(),
            nudge: Default::default(),
            lost: AtomicBool::new(false),
            mine: Mutex::new(mine),
            theirs: Mutex::new(Theirs::open(&dir)),
            known,
            dir,
            local,
            identity: tokio::sync::Mutex::new(identity),
            running: Mutex::default(),
            view: watch::Sender::new(view),
        }));
        account.forget_strangers();
        account.show_friends();
        account
    }

    pub fn view(&self) -> AccountView {
        self.0.view.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<AccountView> {
        self.0.view.subscribe()
    }

    /// Become whoever `words` belong to, with this as their only device. For
    /// someone new they come from [`RecoveryWords::generate`]. Otherwise they may
    /// have had a handle, which [`look`](Self::look) gets back.
    pub async fn become_person(&self, words: &str, device: &str, new: bool) -> Result<()> {
        let words = RecoveryWords::parse(words)?;
        let mut identity = self.edit().await?;
        *identity = Some(Identity::recover(&self.0.dir, &words, device)?);
        self.show(identity.as_ref());
        self.edit_friends(|f| handle::remember(f, &words, new))?;
        self.look_soon();
        Ok(())
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        let id = id.parse().context("that isn't a device")?;
        let mut identity = self.edit().await?;
        let me = identity.as_mut().context(NOBODY)?;
        me.remove(id)?;
        self.show(Some(me));
        Ok(())
    }

    /// Show a code, for a device that is already someone's to link this one.
    pub async fn show_code(&self, device: &str) -> Result<()> {
        let joining = Joining::open(&self.0.dir, device, self.0.local).await?;
        #[cfg(test)]
        tests::ADDR.set(Some(joining.addr().await?));
        let showing = LinkView::Showing {
            code: joining.code().to_string(),
            qr: qr::draw(joining.code())?,
        };
        self.run(showing, |account, turn, answer| async move {
            let asked = joining.wait().await?;
            let digits = asked.digits().to_string();
            account.progress(turn, LinkView::Comparing { digits, name: None });
            if !answer.await.unwrap_or(false) {
                asked.refuse().await;
                return Ok(None);
            }
            let mut identity = account.0.identity.lock().await;
            *identity = Some(asked.accept().await?);
            account.show(identity.as_ref());
            Ok(Some(LinkView::Linked))
        });
        Ok(())
    }

    /// Link the device showing `code` to this one.
    pub async fn link(&self, code: &str) -> Result<()> {
        self.link_at(code, None).await
    }

    async fn link_at(&self, code: &str, addr: Option<EndpointAddr>) -> Result<()> {
        let code: LinkCode = code.parse()?;
        self.ensure_found(&addr)?;
        ensure!(self.view().person.is_some(), NOBODY);
        self.run(LinkView::Finding, |account, turn, answer| async move {
            let mut identity = account.0.identity.lock().await;
            let me = identity.as_mut().context(NOBODY)?;
            let linking = match addr {
                Some(addr) => Linking::find_local(me, &code, addr).await?,
                None => Linking::find(me, &code).await?,
            };
            let comparing = LinkView::Comparing {
                digits: linking.digits().to_string(),
                name: Some(linking.device_name().to_string()),
            };
            account.progress(turn, comparing);
            if !answer.await.unwrap_or(false) {
                linking.refuse().await;
                return Ok(None);
            }
            let confirmed = linking.confirm(me).await;
            // It may be on the list even if it didn't finish.
            account.show(Some(me));
            confirmed.map(|()| Some(LinkView::Linked))
        });
        Ok(())
    }

    /// Show a code, for someone to become a friend with. `name` is what to be
    /// called, from now on.
    pub async fn offer_friendship(&self, name: &str) -> Result<()> {
        let me = self.introduce(name)?;
        let offer = Offer::open(me, self.0.local).await?;
        #[cfg(test)]
        tests::ADDR.set(Some(
            spacetime_wormhole::dialable(&offer.endpoint, true).await?,
        ));
        let showing = LinkView::Showing {
            code: offer.code().to_string(),
            qr: qr::draw(offer.code())?,
        };
        self.run(showing, |account, turn, answer| async move {
            let asker = offer.wait().await?;
            let name = asker.friend.named.shown();
            account.progress(turn, LinkView::Asked { name: name.clone() });
            if !answer.await.unwrap_or(false) {
                asker.refuse().await;
                return Ok(None);
            }
            let friend = asker.accept().await?;
            account.edit_friends(|f| f.add(friend))?;
            Ok(Some(LinkView::Added { name }))
        });
        Ok(())
    }

    /// Ask whoever shows `code` to be friends.
    pub async fn ask_friendship(&self, code: &str, name: &str) -> Result<()> {
        self.ask_at(code, name, None).await
    }

    async fn ask_at(&self, code: &str, name: &str, addr: Option<EndpointAddr>) -> Result<()> {
        let code: LinkCode = code.parse()?;
        self.ensure_found(&addr)?;
        let me = self.introduce(name)?;
        self.run(LinkView::Finding, |account, _, _| async move {
            let save = |friend: Friend| account.edit_friends(|f| f.add(friend));
            let name = befriend::ask(&me, &code, addr, save).await?;
            Ok(Some(LinkView::Added { name }))
        });
        Ok(())
    }

    /// Stop being friends. They aren't told, and see this person as offline.
    pub fn unfriend(&self, person: &str) -> Result<()> {
        let person = self.friend(person)?;
        self.edit_friends(|f| f.remove(person))
    }

    /// Let go of the pages of those who aren't friends any more.
    fn forget_strangers(&self) {
        let known = self.0.known.borrow();
        if let Some(known) = &*known
            && let Err(e) = self.0.theirs.lock().unwrap().only(&known.friends)
        {
            log::warn!("letting go of a page: {e:#}");
        }
    }

    /// This person's own page, as it is on this device.
    pub fn page(&self) -> Result<Profile> {
        let mine = self.0.mine.lock().unwrap();
        Ok(mine.as_ref().context(NOBODY)?.profile().clone())
    }

    /// Change it, here and then everywhere.
    pub fn set_page(&self, page: Profile) -> Result<()> {
        self.edit_page(|mine| mine.save(page))
    }

    /// Take in changes made to its files in an editor.
    pub fn refresh_page(&self) -> Result<()> {
        self.edit_page(Mine::refresh)
    }

    /// The folder its files are in.
    pub fn page_folder(&self) -> Result<PathBuf> {
        let mine = self.0.mine.lock().unwrap();
        Ok(mine.as_ref().context(NOBODY)?.folder().to_path_buf())
    }

    fn edit_page(&self, edit: impl FnOnce(&mut Mine) -> Result<()>) -> Result<()> {
        let mut mine = self.0.mine.lock().unwrap();
        let mine = mine.as_mut().context(NOBODY)?;
        let done = edit(mine);
        // While holding on to it, so that two changes are told in order.
        self.tell_page(mine);
        let page = mine.offer().stamp.hash;
        self.0.view.send_if_modified(|v| {
            let changed = v.page != page;
            v.page = page;
            changed
        });
        done
    }

    /// What friends see of our page, which depends on who they are too.
    fn tell_page(&self, mine: &Mine) {
        self.0.known.send_if_modified(|known| {
            let Some(known) = known else { return false };
            let now = (mine.offer(), mine.top(&known.friends));
            let changed = (&known.page, &known.top) != (&now.0, &now.1);
            (known.page, known.top) = now;
            changed
        });
    }

    /// Whether this person may be on friends' Top 8s, where those friends'
    /// friends see their name.
    pub fn set_listed(&self, yes: bool) -> Result<()> {
        self.edit_friends(|f| {
            f.set_listed(yes);
            Ok(())
        })
    }

    /// For a friend, if there's anything to see.
    pub(crate) fn page_to_show(&self) -> Option<Edition> {
        self.0.mine.lock().unwrap().as_ref()?.for_friends()
    }

    /// For another of this person's devices.
    pub(crate) fn page_to_send(&self) -> Option<Edition> {
        self.0.mine.lock().unwrap().as_ref().map(Mine::edition)
    }

    pub(crate) fn merge_page(&self, theirs: Edition) -> Result<()> {
        self.edit_page(|mine| mine.merge(theirs))
    }

    /// The page of a friend.
    pub fn page_of(&self, person: &str) -> Result<Shown> {
        let owner = self.friend(person)?;
        let mine = self.0.mine.lock().unwrap();
        let known = self.0.known.borrow();
        let friends = &known.as_ref().context(NOBODY)?.friends;
        let theirs = self.0.theirs.lock().unwrap();
        let profile = theirs.get(owner)?;
        // Those we know are shown as we know them.
        let top8 = theirs.top(owner).iter().map(|place| {
            let is = |person| Place::who(owner, person) == place.who;
            if let Some(friend) = friends.iter().find(|f| is(f.person())) {
                let person = friend.person();
                let page = theirs.version(person);
                return Topped {
                    name: friend.named.shown(),
                    picture: theirs.picture(person),
                    person: page.map(|_| person.to_string()),
                };
            }
            let us = mine.as_ref().filter(|m| is(m.person()));
            Topped {
                name: place.name.clone(),
                picture: us.map(|m| m.profile().picture.clone()).unwrap_or_default(),
                person: None,
            }
        });
        let top8 = top8.collect();
        Ok(Shown { profile, top8 })
    }

    pub(crate) fn wants_page(&self, person: PersonId, offer: &Offered) -> bool {
        self.0.theirs.lock().unwrap().wants(person, offer)
    }

    pub(crate) fn keep_page(&self, person: PersonId, copy: Edition) -> Result<()> {
        self.friend(&person.to_string())?;
        self.0.theirs.lock().unwrap().keep(person, copy)?;
        self.show_friends();
        Ok(())
    }

    /// The friend an interface means by `person`.
    fn friend(&self, person: &str) -> Result<PersonId> {
        let known = self.0.known.borrow();
        let friends = &known.as_ref().context(NOBODY)?.friends;
        let mut all = friends.iter().map(Friend::person);
        all.find(|p| p.to_string() == person)
            .context("they aren't your friend")
    }

    /// What friends call this person.
    pub fn name(&self) -> Option<String> {
        let known = self.0.known.borrow();
        let name = known.as_ref()?.friends.me.shown();
        (!name.is_empty()).then_some(name)
    }

    /// What friends call this person, from now on. Does nothing for nobody.
    pub fn set_name(&self, name: &str) {
        if self.view().person.is_some()
            && let Err(e) = self.introduce(name)
        {
            log::debug!("telling friends our name: {e:#}");
        }
    }

    /// Who we are, under a name that may be new.
    fn introduce(&self, name: &str) -> Result<Me> {
        ensure!(!name.trim().is_empty(), "Enter your name first.");
        self.edit_friends(|f| {
            if f.me.shown() != name.trim() {
                f.me = Named::new(name);
            }
            Ok(())
        })?;
        let known = self.0.known.borrow().clone().context(NOBODY)?;
        let on_list = known.list.contains(known.key.public());
        ensure!(on_list, "this device is no longer on your list");
        Ok(Me {
            named: known.friends.me,
            key: known.key,
            list: known.list,
        })
    }

    /// Who we are, as friends know us.
    pub(crate) fn me(&self) -> Result<Me> {
        let name = self.0.known.borrow().as_ref().map(|k| k.friends.me.shown());
        self.introduce(&name.context(NOBODY)?)
    }

    /// What sends things to the directory. Without one, there are no handles.
    pub fn use_directory(&self, directory: Directory) {
        *self.0.directory.lock().unwrap() = Some(directory);
    }

    fn talk(&self) -> Result<Talk<'_>> {
        let directory = self.0.directory.lock().unwrap().clone();
        Ok(Talk {
            account: self,
            directory: directory.context("there's no directory")?,
        })
    }

    /// Keep looking for requests and answers.
    pub async fn keep_looking(&self) {
        handle::run(self.clone()).await;
    }

    pub(crate) async fn nudged(&self) {
        self.0.nudge.notified().await;
    }

    /// Look for requests and answers sooner than it would by itself.
    pub fn look_soon(&self) {
        self.0.nudge.notify_one();
    }

    pub(crate) async fn look(&self) -> Result<()> {
        let _one = self.0.talking.lock().await;
        let ours = self.talk()?.look().await?;
        self.0.lost.store(!ours, Ordering::Relaxed);
        self.show_friends();
        Ok(())
    }

    /// Be found as `@handle` from now on, by friends who'll know us as `name`.
    pub async fn claim_handle(&self, handle: &str, name: &str) -> Result<()> {
        let _one = self.0.talking.lock().await;
        self.introduce(name)?;
        self.talk()?.claim(handle).await?;
        self.0.lost.store(false, Ordering::Relaxed);
        self.show_friends();
        Ok(())
    }

    /// Give it up. Nobody can have it for a while.
    pub async fn release_handle(&self) -> Result<()> {
        let _one = self.0.talking.lock().await;
        self.talk()?.release().await
    }

    /// Ask whoever has a handle to be friends, as `name`.
    pub async fn ask_handle(&self, handle: &str, name: &str) -> Result<()> {
        let _one = self.0.talking.lock().await;
        let me = self.introduce(name)?;
        self.talk()?.ask(handle, me).await
    }

    /// Stop waiting to hear from a handle we asked.
    pub fn forget_asking(&self, handle: &str) -> Result<()> {
        self.edit_friends(|f| {
            handle::forget(f, handle);
            Ok(())
        })
    }

    /// Answer whoever asked by our handle. If it's a yes, they'll know us as `name`.
    pub fn answer_ask(&self, id: &str, reply: Reply, name: &str) -> Result<()> {
        if reply == Reply::Accept {
            self.introduce(name)?;
        }
        self.edit_friends(|f| handle::reply(f, id, reply))?;
        self.look_soon();
        Ok(())
    }

    /// Change our friends and save them, or do neither.
    pub(crate) fn edit_friends<T>(&self, f: impl FnOnce(&mut Friends) -> Result<T>) -> Result<T> {
        let mut out = Err(anyhow::anyhow!(NOBODY));
        self.0.known.send_if_modified(|known| {
            let Some(known) = known else {
                return false;
            };
            let mut friends = known.friends.clone();
            // Another window may have changed them.
            let kept = Friends::load(&self.0.dir, friends.person());
            if let Err(e) = kept.and_then(|kept| friends.merge(&kept)) {
                out = Err(e);
                return false;
            }
            out = f(&mut friends);
            if out.is_err() || friends == known.friends {
                return false;
            }
            if let Err(e) = friends.save(&self.0.dir) {
                out = Err(e);
                return false;
            }
            known.friends = friends;
            true
        });
        if let Some(mine) = &*self.0.mine.lock().unwrap() {
            self.tell_page(mine);
        }
        self.forget_strangers();
        self.show_friends();
        out
    }

    pub(crate) fn heard_from_friend(&self, from: DeviceId, card: &Card) -> Option<PersonId> {
        let heard = self.edit_friends(|f| {
            let person = f.heard(from, &card.named, &card.list, &card.wakes);
            if let Some(person) = person {
                f.heard_listed(person, card.listed);
            }
            Ok(person)
        });
        let person = heard.unwrap_or_else(|e| {
            log::warn!("keeping what a friend said: {e:#}");
            None
        })?;
        if let Some(offer) = &card.page {
            let mut theirs = self.0.theirs.lock().unwrap();
            let heard = theirs.hear(person, offer, &card.top);
            drop(theirs);
            match heard {
                Ok(true) => self.show_friends(),
                Ok(false) => {}
                Err(e) => log::warn!("keeping a friend's Top 8: {e:#}"),
            }
        }
        Some(person)
    }

    pub(crate) fn is_open(&self, device: DeviceId) -> bool {
        self.0.open.lock().unwrap().contains_key(&device)
    }

    /// A friend's device is connected, until what this returns is dropped.
    pub(crate) fn opened(&self, device: DeviceId, person: PersonId) -> Open {
        let mut open = self.0.open.lock().unwrap();
        open.entry(device).or_insert((person, 0)).1 += 1;
        drop(open);
        self.show_friends();
        Open(self.clone(), device)
    }

    /// Ask a friend to the session with this `code`, on every device they have
    /// open.
    pub fn call(&self, person: &str, code: &str) -> Result<()> {
        let person = self.ensure_reachable(person)?;
        let id = SecretKey::generate().public().to_string();
        self.0.calling.send_replace(Some(Calling {
            id: id.clone(),
            person,
            code: code.into(),
            state: CallState::Ringing,
        }));
        self.show_friends();
        let account = self.clone();
        tokio::spawn(async move {
            account.push(person, &id, false);
            let mut calling = account.calling();
            let ringing = |c: &Option<Calling>| {
                let ours = c.as_ref().filter(|c| c.id == id);
                ours.is_some_and(|c| c.state == CallState::Ringing)
            };
            let over = calling.wait_for(|c| !ringing(c));
            if tokio::time::timeout(RINGS, over).await.is_err() {
                account.end_call(&id, Some(CallState::Unanswered));
            }
            account.push(person, &id, true);
        });
        Ok(())
    }

    /// The friend, if they could be called.
    pub fn ensure_reachable(&self, person: &str) -> Result<PersonId> {
        let friend = self.friend(person)?;
        let known = self.0.known.borrow();
        let phone = known.as_ref().and_then(|k| k.friends.get(friend));
        let open = self.0.open.lock().unwrap();
        ensure!(
            open.values().any(|(p, _)| *p == friend) || phone.is_some_and(rings),
            "they aren't online"
        );
        Ok(friend)
    }

    /// Ring all of a friend's phones, or stop. Those that are open may be about
    /// to be put away, so they aren't left out.
    fn push(&self, person: PersonId, call: &str, stop: bool) {
        let known = self.0.known.borrow();
        let Some(known) = known.as_ref() else { return };
        let Some(friend) = known.friends.get(person) else {
            return;
        };
        for (id, wake) in &friend.wakes {
            if !friend.list.contains(*id) {
                continue;
            }
            match wake::seal(&known.key, *id, wake, call, stop) {
                // Fails if nothing passes them on.
                Ok(Some(push)) => drop(self.0.pushes.send(push)),
                Ok(None) => {}
                Err(e) => log::warn!("ringing a phone: {e:#}"),
            }
        }
    }

    /// Rings for whoever wakes phones.
    pub fn pushes(&self) -> broadcast::Receiver<Push> {
        self.0.pushes.subscribe()
    }

    /// Where this device can be woken, for friends to know. A new one after
    /// `None` keeps out whoever knew the last.
    pub fn set_address(&self, address: Option<Address>) -> Result<()> {
        let known = self.0.known.borrow().clone().context(NOBODY)?;
        let me = known.key.public();
        self.edit_friends(|f| {
            let before = f.wakes.get(&me);
            if before.and_then(|w| w.address.as_ref()) != address.as_ref() {
                let wake = Wake::new(address, before)?;
                f.wakes.insert(me, wake);
            }
            Ok(())
        })
    }

    /// Stop calling, or put away how it went.
    pub fn hang_up(&self) {
        self.0.calling.send_replace(None);
        self.show_friends();
    }

    /// Our call `id` is over, if it's still ringing.
    fn end_call(&self, id: &str, how: Option<CallState>) -> bool {
        let ended = self.0.calling.send_if_modified(|calling| {
            let ringing = |c: &&mut Calling| c.id == id && c.state == CallState::Ringing;
            let Some(call) = calling.as_mut().filter(ringing) else {
                return false;
            };
            match how {
                Some(state) => call.state = state,
                None => *calling = None,
            }
            true
        });
        if ended {
            self.show_friends();
        }
        ended
    }

    /// The code of the session that a call is to.
    pub fn code_of(&self, call: &str) -> Result<String> {
        let ringing = self.0.ringing.lock().unwrap();
        let ring = ringing.iter().find(|r| r.call == call);
        Ok(ring.context("they've stopped calling")?.code.clone())
    }

    /// Say that we're coming, as `guest`, or not.
    pub fn answer_call(&self, call: &str, guest: Option<String>) {
        self.0.ringing.lock().unwrap().retain(|r| {
            if r.call == call {
                // Fails if they've just gone, which ends the call anyway.
                let _ = self.0.answers.send(Answer {
                    to: r.from,
                    call: call.into(),
                    guest: guest.clone(),
                });
            }
            r.call != call
        });
        self.show_friends();
    }

    /// Guests who answered a call of ours, and needn't knock.
    pub fn coming(&self) -> broadcast::Receiver<String> {
        self.0.coming.subscribe()
    }

    pub(crate) fn calling(&self) -> watch::Receiver<Option<Calling>> {
        self.0.calling.subscribe()
    }

    pub(crate) fn answers(&self) -> broadcast::Receiver<Answer> {
        self.0.answers.subscribe()
    }

    pub(crate) fn rung(&self, from: DeviceId, call: String, code: String) {
        let Some(person) = self.person_at(from) else {
            return;
        };
        if call.len() > MAX_CODE || code.len() > MAX_CODE {
            return;
        }
        let mut ringing = self.0.ringing.lock().unwrap();
        // One at a time from each, and the latest is the one they mean.
        ringing.retain(|r| r.person != person);
        ringing.push(Ring {
            from,
            person,
            call,
            code,
        });
        drop(ringing);
        self.show_friends();
    }

    pub(crate) fn stopped_ringing(&self, from: DeviceId, call: &str) {
        let mut ringing = self.0.ringing.lock().unwrap();
        ringing.retain(|r| r.from != from || r.call != call);
        drop(ringing);
        self.show_friends();
    }

    pub(crate) fn heard_answer(&self, from: DeviceId, call: &str, guest: Option<String>) {
        // Only from whoever was called.
        let calling = self.0.calling.borrow().as_ref().map(|c| c.person);
        if calling.is_none() || calling != self.person_at(from) {
            return;
        }
        let how = guest.is_none().then_some(CallState::Declined);
        if self.end_call(call, how)
            && let Some(guest) = guest
        {
            let _ = self.0.coming.send(guest);
        }
    }

    /// Whose connected device this is.
    fn person_at(&self, device: DeviceId) -> Option<PersonId> {
        let open = self.0.open.lock().unwrap();
        open.get(&device).map(|(person, _)| *person)
    }

    fn show_friends(&self) {
        let known = self.0.known.borrow();
        let open = self.0.open.lock().unwrap();
        let theirs = self.0.theirs.lock().unwrap();
        let friends = known.iter().flat_map(|k| k.friends.iter());
        let mut friends: Vec<_> = friends
            .map(|f| FriendView {
                person: f.person().to_string(),
                name: f.named.shown(),
                online: open.values().any(|(p, _)| *p == f.person()),
                rings: rings(f),
                page: theirs.version(f.person()),
                listed: f.listed.map(|l| l.yes),
            })
            .collect();
        friends.sort_by_cached_key(|f| (f.name.to_lowercase(), f.person.clone()));
        let name = |person: PersonId| {
            let known = known.as_ref().and_then(|k| k.friends.get(person));
            known.map(|f| f.named.shown())
        };
        let calling = self.0.calling.borrow();
        let calling = calling.as_ref().and_then(|c| {
            Some(CallingView {
                person: c.person.to_string(),
                name: name(c.person)?,
                state: c.state,
            })
        });
        let ringing = self.0.ringing.lock().unwrap();
        let ringing: Vec<_> = (ringing.iter())
            .filter_map(|r| {
                Some(RingView {
                    call: r.call.clone(),
                    name: name(r.person)?,
                })
            })
            .collect();
        let listed = known.as_ref().is_some_and(|k| k.friends.listed.yes);
        let lost = self.0.lost.load(Ordering::Relaxed);
        let handles = known.as_ref().map(|k| k.friends.handles.view(lost));
        let (handle, asks, asked) = handles.unwrap_or_default();
        self.0.view.send_if_modified(|v| {
            let now = AccountView {
                friends,
                calling,
                ringing,
                listed,
                handle,
                asks,
                asked,
                ..v.clone()
            };
            let changed = *v != now;
            *v = now;
            changed
        });
    }

    pub(crate) fn set_endpoint(&self, endpoint: &Endpoint) {
        *self.0.endpoint.lock().unwrap() = Some(endpoint.clone());
    }

    /// Say goodbye, so that friends needn't find out by themselves.
    pub async fn close(&self) {
        let endpoint = self.0.endpoint.lock().unwrap().take();
        if let Some(endpoint) = endpoint {
            endpoint.close().await;
        }
    }

    /// Nothing can be found by its code without the network.
    fn ensure_found(&self, addr: &Option<EndpointAddr>) -> Result<()> {
        ensure!(
            addr.is_some() || !self.0.local,
            "SPACETIME_LOCAL is set, and a code can only be found over the network"
        );
        Ok(())
    }

    /// Whether the digits are the same on both devices, or to be friends.
    pub fn answer(&self, matches: bool) {
        let mut running = self.0.running.lock().unwrap();
        let (_, Some(now)) = &mut *running else {
            return;
        };
        let Some(answer) = now.answer.take() else {
            return;
        };
        // Shown before the task hears of it, which may finish at once.
        self.0.view.send_modify(|v| {
            v.linking = matches.then_some(LinkView::Finishing);
        });
        // If it isn't listening, it has failed and is about to say so.
        let _ = answer.send(matches);
    }

    /// Give up linking, or put away how it went.
    pub fn stop(&self) {
        let mut running = self.0.running.lock().unwrap();
        running.0 += 1;
        if let Some(now) = running.1.take() {
            now.task.abort();
        }
        self.0.view.send_modify(|v| v.linking = None);
    }

    /// Start linking, instead of whatever linking there was. `link` returns
    /// how it went, or `None` if its person said no.
    fn run<F>(
        &self,
        first: LinkView,
        link: impl FnOnce(Self, u64, oneshot::Receiver<bool>) -> F + Send + 'static,
    ) where
        F: Future<Output = Result<Option<LinkView>>> + Send + 'static,
    {
        self.stop();
        let mut running = self.0.running.lock().unwrap();
        let turn = running.0;
        self.0.view.send_modify(|v| v.linking = Some(first));
        let (tx, rx) = oneshot::channel();
        let account = self.clone();
        let task = tokio::spawn(async move {
            let shown = match link(account.clone(), turn, rx).await {
                Ok(shown) => shown,
                Err(e) => Some(LinkView::Failed {
                    why: format!("{e:#}"),
                }),
            };
            account.progress(turn, shown);
        });
        running.1 = Some(Running {
            task: task.abort_handle(),
            answer: Some(tx),
        });
    }

    fn progress(&self, turn: u64, linking: impl Into<Option<LinkView>>) {
        let running = self.0.running.lock().unwrap();
        if running.0 == turn {
            self.0.view.send_modify(|v| v.linking = linking.into());
        }
    }

    /// Tell this person's other devices about changes to the list, and hear of
    /// theirs, for as long as this is polled.
    pub async fn keep_in_step(&self) {
        sync::run(self, self.0.local).await;
    }

    pub(crate) fn known(&self) -> watch::Receiver<Option<Known>> {
        self.0.known.subscribe()
    }

    /// Take in the list as `from` has it, which has shown it is that device.
    /// Returns what we know after that, or `None` if it's no business of theirs.
    pub(crate) async fn hear(
        &self,
        from: DeviceId,
        theirs: &DeviceList,
        friends: Option<&Friends>,
    ) -> Option<Known> {
        let mut identity = self.0.identity.lock().await;
        let me = identity.as_mut()?;
        if me.person() != theirs.person() {
            return None;
        }
        // Once removed, a device has no more say, or a thief could go on to
        // remove the others. Only the recovery code beats that.
        if theirs.supersedes(me.list()) || me.list().contains(from) {
            match me.merge(theirs) {
                Ok(true) => self.show(Some(me)),
                Ok(false) => {}
                Err(e) => log::warn!("the device list from another device: {e:#}"),
            }
        }
        if let Some(friends) = friends
            && me.list().contains(from)
            && let Err(e) = self.edit_friends(|f| f.merge(friends))
        {
            log::warn!("the friends from another device: {e:#}");
        }
        self.0.known.borrow().clone()
    }

    /// Waits out a moment's work, but not another device being linked.
    async fn edit(&self) -> Result<MutexGuard<'_, Option<Identity>>> {
        tokio::time::timeout(PATIENCE, self.0.identity.lock())
            .await
            .context(BUSY)
    }

    fn show(&self, identity: Option<&Identity>) {
        let mut mine = self.0.mine.lock().unwrap();
        if mine.as_ref().map(Mine::person) != identity.map(Identity::person) {
            *mine = identity.map(|me| Mine::open(&self.0.dir, me.person()));
        }
        let page = mine.as_ref().map(Mine::offer).unwrap_or_default();
        let version = page.stamp.hash.clone();
        let known = identity.and_then(|me| {
            let before = self.0.known.borrow().as_ref().map(|k| k.friends.clone());
            let friends = match before.filter(|f| f.person() == me.person()) {
                Some(friends) => Ok(friends),
                None => Friends::load(&self.0.dir, me.person()),
            };
            let friends = friends.inspect_err(|e| log::error!("{e:#}"));
            Some(Known::of(me, friends.ok()?, mine.as_ref()))
        });
        self.0.known.send_replace(known);
        drop(mine);
        self.0.view.send_modify(|v| {
            describe(v, identity);
            v.page = version;
        });
        self.show_friends();
    }
}

/// See [`Account::opened`].
pub(crate) struct Open(Account, DeviceId);

impl Drop for Open {
    fn drop(&mut self) {
        let mut open = self.0.0.open.lock().unwrap();
        if let Some((_, times)) = open.get_mut(&self.1) {
            *times -= 1;
            if *times == 0 {
                open.remove(&self.1);
                // Nor is it calling any more.
                let mut ringing = self.0.0.ringing.lock().unwrap();
                ringing.retain(|r| r.from != self.1);
            }
        }
        drop(open);
        self.0.show_friends();
    }
}

/// How long a call rings.
const RINGS: Duration = Duration::from_secs(45);
/// Of a session, with room to spare.
const MAX_CODE: usize = 1024;
const PATIENCE: Duration = Duration::from_secs(2);
const BUSY: &str = "another device is being linked: finish that first";
const NOBODY: &str = "this device isn't anybody's yet";

// Without what's in it, such as the key.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account")
    }
}

impl Vouch for Account {
    fn prove(&self, host: EndpointId, guest: EndpointId) -> Option<String> {
        let known = self.0.known.borrow().clone();
        let me = known.as_ref().map(|k| (&k.key, &k.list, &k.friends));
        let proof = knock::prove(me, |id| self.is_open(id), Visit { host, guest });
        proof.inspect_err(|e| log::warn!("knocking: {e:#}")).ok()
    }

    fn recognize(&self, host: EndpointId, guest: EndpointId, proof: &str) -> Option<String> {
        let known = self.0.known.borrow().clone()?;
        let visit = Visit { host, guest };
        let person = knock::recognize(&known.key, &known.friends, visit, proof)?;
        Some(person.to_string())
    }
}

/// Whether they have a phone that can be woken.
fn rings(friend: &Friend) -> bool {
    let mut wakes = friend.wakes.iter();
    wakes.any(|(id, w)| w.address.is_some() && friend.list.contains(*id))
}

fn describe(view: &mut AccountView, identity: Option<&Identity>) {
    let Some(me) = identity else { return };
    view.person = Some(me.person().to_string());
    view.current = me.is_current();
    view.devices = me
        .devices()
        .into_iter()
        .map(|d| DeviceView {
            this: d.id == me.device(),
            id: d.id.to_string(),
            name: d.name,
            added_at_ms: d
                .added_at
                .duration_since(UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as u64),
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::Chunk;
    use spacetime_wormhole::{
        BlobReceiver, ChunkCounts, ChunkReceiver, Hello, Node, NodeConfig, bind_endpoint,
    };
    use tempfile::{TempDir, tempdir};

    thread_local! {
        /// Where the last code shown can be found on this machine.
        pub static ADDR: std::cell::RefCell<Option<EndpointAddr>> = const { std::cell::RefCell::new(None) };
    }

    async fn until(account: &Account, want: impl Fn(&AccountView) -> bool) -> AccountView {
        let mut views = account.watch();
        let found = views.wait_for(|v| want(v));
        let found = tokio::time::timeout(Duration::from_secs(20), found).await;
        found.expect("it never came to that").unwrap().clone()
    }

    fn digits(view: &AccountView) -> Option<&str> {
        match view.linking.as_ref()? {
            LinkView::Comparing { digits, .. } => Some(digits),
            _ => None,
        }
    }

    fn failed(view: &AccountView) -> bool {
        matches!(view.linking, Some(LinkView::Failed { .. }))
    }

    async fn laptop() -> (TempDir, Account) {
        let dir = tempdir().unwrap();
        let account = Account::open(dir.path().join("identity"), true);
        assert_eq!(account.view().person, None);
        let words: Vec<_> = RecoveryWords::generate().unwrap().words().collect();
        let words = words.join(" ");
        account.become_person(&words, "laptop", true).await.unwrap();
        (dir, account)
    }

    /// Up to where both show digits.
    async fn comparing(laptop: &Account, phone: &Account) {
        phone.show_code("phone").await.unwrap();
        let Some(LinkView::Showing { code, .. }) = phone.view().linking else {
            panic!("no code");
        };
        let addr = ADDR.take().unwrap();
        laptop.link_at(&code, Some(addr)).await.unwrap();
        let (a, b) = tokio::join!(
            until(laptop, |v| digits(v).is_some()),
            until(phone, |v| digits(v).is_some())
        );
        assert_eq!(digits(&a), digits(&b));
    }

    #[tokio::test]
    async fn linking_is_shown_step_by_step() {
        let (_a, laptop) = laptop().await;
        let b = tempdir().unwrap();
        let phone = Account::open(b.path().into(), true);
        comparing(&laptop, &phone).await;
        assert!(laptop.remove(&laptop.view().devices[0].id).await.is_err());

        phone.answer(true);
        assert_eq!(phone.view().linking, Some(LinkView::Finishing));
        laptop.answer(true);
        let linked = |v: &AccountView| v.linking == Some(LinkView::Linked);
        let (a, b) = tokio::join!(until(&laptop, linked), until(&phone, linked));
        assert_eq!(a.person, b.person);
        assert_eq!((a.devices.len(), b.devices.len()), (2, 2));
        let this = |v: &AccountView| v.devices.iter().find(|d| d.this).unwrap().name.clone();
        assert_eq!((this(&a), this(&b)), ("laptop".into(), "phone".into()));

        laptop.stop();
        assert_eq!(laptop.view().linking, None);
        let phones = b.devices.iter().find(|d| d.this).unwrap();
        laptop.remove(&phones.id).await.unwrap();
        assert_eq!(laptop.view().devices.len(), 1);
    }

    fn asked(view: &AccountView) -> bool {
        matches!(view.linking, Some(LinkView::Asked { .. }))
    }

    /// Up to where the one with the code is asked.
    async fn asking(shower: &Account, asker: &Account) {
        shower.offer_friendship("Zach").await.unwrap();
        let Some(LinkView::Showing { code, .. }) = shower.view().linking else {
            panic!("no code");
        };
        let addr = ADDR.take().unwrap();
        asker.ask_at(&code, "Ana", Some(addr)).await.unwrap();
        until(shower, asked).await;
    }

    #[tokio::test]
    async fn two_people_become_friends_only_if_both_want_to() {
        let ((dir, zach), (_b, ana)) = (laptop().await, laptop().await);
        assert!(zach.offer_friendship("  ").await.is_err());

        asking(&zach, &ana).await;
        zach.answer(false);
        until(&ana, failed).await;
        assert!(zach.view().friends.is_empty() && ana.view().friends.is_empty());

        asking(&zach, &ana).await;
        zach.answer(true);
        let added = |v: &AccountView| matches!(v.linking, Some(LinkView::Added { .. }));
        let (z, a) = tokio::join!(until(&zach, added), until(&ana, added));
        assert_eq!(
            (z.friends[0].name.as_str(), a.friends[0].name.as_str()),
            ("Ana", "Zach")
        );
        assert_eq!(Some(&z.friends[0].person), a.person.as_ref());
        assert!(!z.friends[0].online);

        // Kept, and another window's change isn't undone by this one's.
        let again = Account::open(dir.path().join("identity"), true);
        assert_eq!(again.view().friends, z.friends);
        again.unfriend(&z.friends[0].person).unwrap();
        zach.introduce("Zachariah").unwrap();
        assert!(zach.view().friends.is_empty());
        assert!(zach.unfriend(&z.friends[0].person).is_err());
    }

    struct NoRecordings;
    impl ChunkReceiver for NoRecordings {
        fn hello(&self, _: EndpointId, _: &Hello) -> Result<ChunkCounts> {
            anyhow::bail!("not in this test")
        }
        fn chunk(&self, _: EndpointId, _: &str, _: &Chunk) -> Result<u64> {
            anyhow::bail!("not in this test")
        }
        fn end(&self, _: EndpointId, _: &str, _: &ChunkCounts) -> Result<()> {
            anyhow::bail!("not in this test")
        }
    }

    async fn in_session(name: &str, host: bool, account: Option<&Account>) -> Node {
        let cfg = NodeConfig {
            name: name.into(),
            on_call: Arc::new(|_| {}),
            recordings: host.then(|| BlobReceiver(Arc::new(NoRecordings))),
            friends: account.map(|a| Arc::new(a.clone()) as Arc<dyn Vouch>),
        };
        Node::spawn(bind_endpoint(true).await.unwrap(), true, cfg)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_host_knows_a_friend_from_someone_with_their_name() {
        let ((_a, zach), (_b, ana), (_c, other)) = (laptop().await, laptop().await, laptop().await);
        asking(&zach, &ana).await;
        zach.answer(true);
        until(&zach, |v| !v.friends.is_empty()).await;
        until(&ana, |v| !v.friends.is_empty()).await;

        let host = in_session("Zach", true, Some(&zach)).await;
        let addr = host.addr().await.unwrap();
        // One friend, someone who isn't, and an app from before there were proofs.
        let guests = [
            in_session("Annie", false, Some(&ana)).await,
            in_session("Ana", false, Some(&other)).await,
            in_session("Ana", false, None).await,
        ];
        for guest in &guests {
            guest.call().join(addr.clone());
        }
        let everyone = async {
            while host.call().knocks().len() < guests.len() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let everyone = tokio::time::timeout(Duration::from_secs(20), everyone);
        everyone.await.expect("not everyone knocked");
        let knocks = host.call().knocks();
        let friend = |guest: &Node| {
            let knock = knocks.iter().find(|k| k.peer == guest.id()).unwrap();
            knock.friend.clone()
        };
        assert_eq!(friend(&guests[0]), ana.view().person);
        assert_eq!((friend(&guests[1]), friend(&guests[2])), (None, None));
        for node in guests.iter().chain([&host]) {
            node.close().await;
        }
    }

    #[tokio::test]
    async fn nobody_is_their_own_friend() {
        let (dir, zach) = laptop().await;
        let same = Account::open(dir.path().join("identity"), true);
        zach.offer_friendship("Zach").await.unwrap();
        let Some(LinkView::Showing { code, .. }) = zach.view().linking else {
            panic!("no code");
        };
        let addr = ADDR.take().unwrap();
        same.ask_at(&code, "Zach", Some(addr)).await.unwrap();
        // The one showing it takes no notice, and goes on waiting.
        until(&same, failed).await;
        assert!(matches!(
            zach.view().linking,
            Some(LinkView::Showing { .. })
        ));
        assert!(zach.view().friends.is_empty());
    }

    #[tokio::test]
    async fn saying_no_or_giving_up_ends_it_on_both() {
        let (_a, laptop) = laptop().await;
        let b = tempdir().unwrap();
        let phone = Account::open(b.path().into(), true);

        comparing(&laptop, &phone).await;
        phone.answer(true);
        laptop.answer(false);
        assert_eq!(laptop.view().linking, None);
        until(&phone, failed).await;

        // Closing the window it was in, say.
        comparing(&laptop, &phone).await;
        laptop.answer(true);
        phone.stop();
        until(&laptop, failed).await;
        assert_eq!(phone.view(), AccountView::default());
        assert_eq!(laptop.view().devices.len(), 1);
        // And nothing is left holding on.
        let itself = laptop.view().devices[0].id.clone();
        let err = laptop.remove(&itself).await.unwrap_err();
        assert!(err.to_string().contains("itself"), "{err}");
    }

    #[tokio::test]
    async fn an_unreadable_identity_is_reported_and_kept() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("identity.json");
        std::fs::write(&file, "{").unwrap();
        let account = Account::open(dir.path().into(), true);
        assert!(account.view().problem.is_some());
        assert!(account.show_code("phone").await.is_err());
        let words: Vec<_> = RecoveryWords::generate().unwrap().words().collect();
        assert!(
            account
                .become_person(&words.join(" "), "x", false)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    }
}
