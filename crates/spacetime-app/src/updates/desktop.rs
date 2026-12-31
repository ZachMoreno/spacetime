//! Computers: Tauri's updater, which only takes what our key has signed.

use anyhow::Result;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

pub type Found = Update;
pub const POSSIBLE: bool = true;
const DOWNLOADS: &str = "https://github.com/ZachMoreno/spacetime/releases?q=Desktop&expanded=true";

/// Of Linux's packages, only an AppImage is the user's own to replace.
pub fn installs() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some()
}

pub fn version(update: &Update) -> String {
    update.version.clone()
}

pub async fn look(app: &AppHandle) -> Result<Option<Update>> {
    Ok(app.updater()?.check().await?)
}

/// `None` if it's for the user to install.
pub async fn download(
    _: &AppHandle,
    update: &Update,
    progress: impl Fn(u64, Option<u64>),
) -> Result<Option<Vec<u8>>> {
    if !installs() {
        return Ok(None);
    }
    let mut done = 0;
    let got = |n: usize, all| {
        done += n as u64;
        progress(done, all);
    };
    Ok(Some(update.download(got, || {}).await?))
}

pub async fn install(
    app: &AppHandle,
    update: &Update,
    ready: Option<Vec<u8>>,
    goodbye: impl Future<Output = ()>,
) -> Result<()> {
    let Some(bytes) = ready else {
        #[cfg(target_os = "linux")]
        std::process::Command::new("xdg-open")
            .arg(DOWNLOADS)
            .spawn()?;
        #[cfg(not(target_os = "linux"))]
        let _ = DOWNLOADS;
        return Ok(());
    };
    // On Windows installing closes the app at once, so that comes last. Elsewhere
    // it can still fail, and then the app goes on as it was.
    if cfg!(windows) {
        goodbye.await;
        update.install(bytes)?;
    } else {
        update.install(bytes)?;
        goodbye.await;
    }
    app.restart()
}
