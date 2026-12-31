//! Newer versions: finding out about them, and installing one when asked to.
//!
//! What there is is listed in a small file on the website. Nothing about this
//! device goes with the question. Nothing is installed without being asked for,
//! nor during a session.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use spacetime_identity::Account;
use spacetime_session::Studio;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Notify;

#[cfg(desktop)]
#[path = "updates/desktop.rs"]
mod system;
#[cfg(target_os = "android")]
#[path = "updates/android.rs"]
mod system;
/// Apple only lets its own store do this.
#[cfg(target_os = "ios")]
#[path = "updates/ios.rs"]
mod system;

/// Not in the way of starting up.
const FIRST: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// After not getting through.
const AGAIN: Duration = Duration::from_secs(60 * 60);
const SETTINGS: &str = "updates.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdateView {
    /// Whether to look at all.
    pub checks: bool,
    /// Whether there's any point in looking, on this system.
    pub possible: bool,
    pub current: String,
    /// The newer version there is.
    pub version: Option<String>,
    /// False if it can only be downloaded, to install by hand.
    pub installs: bool,
    pub progress: Progress,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Progress {
    #[default]
    Idle,
    Downloading {
        percent: Option<u8>,
    },
    Installing,
    Failed {
        why: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Settings {
    checks: bool,
}

struct Inner {
    app: AppHandle,
    studio: Studio,
    account: Account,
    settings: PathBuf,
    view: Mutex<UpdateView>,
    found: tokio::sync::Mutex<Option<system::Found>>,
    /// To look now rather than later.
    look: Notify,
}

#[derive(Clone)]
pub struct Updates(Arc<Inner>);

impl Updates {
    /// Starts looking. `config` is where settings are kept.
    pub fn start(app: AppHandle, studio: Studio, account: Account, config: PathBuf) -> Self {
        let settings = config.join(SETTINGS);
        // Unreadable is as good as never set.
        let kept = std::fs::read(&settings).ok();
        let kept = kept.and_then(|json| serde_json::from_slice::<Settings>(&json).ok());
        let view = UpdateView {
            checks: kept.is_none_or(|s| s.checks),
            possible: system::POSSIBLE,
            current: app.package_info().version.to_string(),
            installs: system::installs(),
            ..Default::default()
        };
        let updates = Self(Arc::new(Inner {
            app,
            studio,
            account,
            settings,
            view: Mutex::new(view),
            found: Default::default(),
            look: Notify::new(),
        }));
        if system::POSSIBLE {
            tauri::async_runtime::spawn(updates.clone().keep_looking());
        }
        updates
    }

    fn view(&self) -> UpdateView {
        self.0.view.lock().unwrap().clone()
    }

    fn show(&self, change: impl FnOnce(&mut UpdateView)) {
        let mut view = self.0.view.lock().unwrap();
        let before = view.clone();
        change(&mut view);
        if *view != before {
            self.0.app.emit("update", view.clone()).ok();
        }
    }

    async fn keep_looking(self) {
        tokio::time::sleep(FIRST).await;
        loop {
            let mut wait = EVERY;
            if self.view().checks {
                match self.look().await {
                    Ok(()) => {}
                    Err(e) => {
                        log::info!("looking for a newer version: {e:#}");
                        wait = AGAIN;
                    }
                }
            }
            let _ = tokio::time::timeout(wait, self.0.look.notified()).await;
        }
    }

    async fn look(&self) -> Result<()> {
        // Taken while one is being installed, which is no time to look.
        let Ok(mut found) = self.0.found.try_lock() else {
            return Ok(());
        };
        let newer = system::look(&self.0.app).await?;
        self.show(|v| v.version = newer.as_ref().map(system::version));
        *found = newer;
        Ok(())
    }

    /// Installing closes the app, so nothing may be lost by it.
    async fn ensure_idle(&self) -> Result<()> {
        let now = self.0.studio.snapshot().await;
        ensure!(now.session.is_none(), "Leave the session first.");
        ensure!(
            now.uploading.is_none(),
            "Your recording is still being sent. Update once that's done."
        );
        Ok(())
    }

    async fn install(&self) -> Result<()> {
        let mut found = self.0.found.try_lock().context("It's already updating.")?;
        self.ensure_idle().await?;
        let update = found.as_mut().context("There's nothing newer.")?;
        self.show(|v| v.progress = Progress::Downloading { percent: None });
        let progress = |done: u64, all: Option<u64>| {
            let percent = all
                .filter(|a| *a > 0)
                .map(|a| (done * 100 / a).min(100) as u8);
            self.show(|v| v.progress = Progress::Downloading { percent });
        };
        let ready = system::download(&self.0.app, update, progress).await?;
        // That took a while.
        self.ensure_idle().await?;
        self.show(|v| v.progress = Progress::Installing);
        let goodbye = async {
            if let Err(e) = self.0.studio.leave().await {
                log::warn!("closing the studio: {e:#}");
            }
            self.0.account.close().await;
        };
        system::install(&self.0.app, update, ready, goodbye).await?;
        self.show(|v| v.progress = Progress::Idle);
        Ok(())
    }
}

#[tauri::command]
pub async fn update_view(updates: State<'_, Updates>) -> Result<UpdateView, String> {
    Ok(updates.view())
}

#[tauri::command]
pub async fn install_update(updates: State<'_, Updates>) -> Result<(), String> {
    updates.install().await.map_err(|e| {
        log::error!("updating: {e:#}");
        let why = format!("{e:#}");
        updates.show(|v| v.progress = Progress::Failed { why: why.clone() });
        why
    })
}

#[tauri::command]
pub async fn check_for_updates(on: bool, updates: State<'_, Updates>) -> Result<(), String> {
    let save = || {
        if let Some(dir) = updates.0.settings.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &updates.0.settings,
            serde_json::to_vec(&Settings { checks: on })?,
        )?;
        anyhow::Ok(())
    };
    save().map_err(|e| format!("Couldn't keep that setting: {e:#}"))?;
    updates.show(|v| {
        v.checks = on;
        if !on {
            v.version = None;
        }
    });
    if on {
        updates.0.look.notify_one();
    }
    Ok(())
}
