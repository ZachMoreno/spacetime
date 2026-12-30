//! Who this device is, and linking another, as something for an interface to
//! show. Every change comes out as one whole [`AccountView`].

use crate::identity::Identity;
use crate::link::{Joining, LinkCode, Linking};
use crate::qr::{self, Drawing};
use crate::words::RecoveryWords;
use anyhow::{Context, Result, ensure};
use iroh::EndpointAddr;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tokio::sync::{oneshot, watch};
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
    pub linking: Option<LinkView>,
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
        describe(&mut view, identity.as_ref());
        Self(Arc::new(Inner {
            dir,
            local,
            identity: tokio::sync::Mutex::new(identity),
            running: Mutex::default(),
            view: watch::Sender::new(view),
        }))
    }

    pub fn view(&self) -> AccountView {
        self.0.view.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<AccountView> {
        self.0.view.subscribe()
    }

    /// Become whoever `words` belong to, with this as their only device. For
    /// someone new they come from [`RecoveryWords::generate`].
    pub async fn become_person(&self, words: &str, device: &str) -> Result<()> {
        let words = RecoveryWords::parse(words)?;
        let mut identity = self.0.identity.try_lock().context(BUSY)?;
        *identity = Some(Identity::recover(&self.0.dir, &words, device)?);
        self.show(identity.as_ref());
        Ok(())
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        let id = id.parse().context("that isn't a device")?;
        let mut identity = self.0.identity.try_lock().context(BUSY)?;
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
                return Ok(false);
            }
            let mut identity = account.0.identity.lock().await;
            *identity = Some(asked.accept().await?);
            account.show(identity.as_ref());
            Ok(true)
        });
        Ok(())
    }

    /// Link the device showing `code` to this one.
    pub async fn link(&self, code: &str) -> Result<()> {
        self.link_at(code, None).await
    }

    async fn link_at(&self, code: &str, addr: Option<EndpointAddr>) -> Result<()> {
        let code: LinkCode = code.parse()?;
        ensure!(
            addr.is_some() || !self.0.local,
            "SPACETIME_LOCAL is set, and a code can only be found over the network"
        );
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
                return Ok(false);
            }
            let confirmed = linking.confirm(me).await;
            // It may be on the list even if it didn't finish.
            account.show(Some(me));
            confirmed.map(|()| true)
        });
        Ok(())
    }

    /// Whether the digits are the same on both devices.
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
    /// whether it did, or `false` if its person said no.
    fn run<F>(
        &self,
        first: LinkView,
        link: impl FnOnce(Self, u64, oneshot::Receiver<bool>) -> F + Send + 'static,
    ) where
        F: Future<Output = Result<bool>> + Send + 'static,
    {
        self.stop();
        let mut running = self.0.running.lock().unwrap();
        let turn = running.0;
        self.0.view.send_modify(|v| v.linking = Some(first));
        let (tx, rx) = oneshot::channel();
        let account = self.clone();
        let task = tokio::spawn(async move {
            let shown = match link(account.clone(), turn, rx).await {
                Ok(true) => Some(LinkView::Linked),
                Ok(false) => None,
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

    fn show(&self, identity: Option<&Identity>) {
        self.0.view.send_modify(|v| describe(v, identity));
    }
}

const BUSY: &str = "another device is being linked: finish that first";
const NOBODY: &str = "this device isn't anybody's yet";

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
    use std::time::Duration;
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
        account.become_person(&words, "laptop").await.unwrap();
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
        assert!(account.become_person(&words.join(" "), "x").await.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    }
}
