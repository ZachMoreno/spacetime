//! Android: fetch the package and hand it to the system, which asks the user, and
//! refuses any that isn't signed by whoever signed this one.

use crate::{phone, web};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::io::AsyncWriteExt;

const LIST: &str = "https://zachmoreno.github.io/spacetime/updates/android.json";
/// Wherever else a list says to look isn't ours.
const OURS: &str = "https://github.com/ZachMoreno/spacetime/releases/download/";
const PATIENCE: Duration = Duration::from_secs(20);
const MAX_LIST: usize = 64 * 1024;
const MAX_PACKAGE: u64 = 500 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Found {
    version: Version,
    url: String,
    sha256: String,
}

pub const POSSIBLE: bool = true;

pub fn installs() -> bool {
    true
}

pub fn version(found: &Found) -> String {
    found.version.to_string()
}

pub async fn look(app: &AppHandle) -> Result<Option<Found>> {
    let list = web::client(PATIENCE)?.get(LIST).send().await?;
    let list = list.error_for_status()?.bytes().await?;
    ensure!(list.len() <= MAX_LIST, "too long a list");
    let found: Found = serde_json::from_slice(&list)?;
    ensure!(found.url.starts_with(OURS), "it's not one of ours");
    Ok((found.version > app.package_info().version).then_some(found))
}

pub async fn download(
    app: &AppHandle,
    found: &Found,
    progress: impl Fn(u64, Option<u64>),
) -> Result<PathBuf> {
    let dir = app.path().app_cache_dir()?.join("updates");
    tokio::fs::create_dir_all(&dir).await?;
    // Over the last one, so they don't pile up.
    let path = dir.join("spacetime.apk");
    let mut package = web::client(PATIENCE)?.get(&found.url).send().await?;
    package = package.error_for_status()?;
    let all = package.content_length();
    let (mut file, mut hash, mut done) = (tokio::fs::File::create(&path).await?, Sha256::new(), 0);
    while let Some(part) = package.chunk().await? {
        done += part.len() as u64;
        ensure!(done <= MAX_PACKAGE, "it's far too big");
        hash.update(&part);
        file.write_all(&part).await?;
        progress(done, all);
    }
    file.sync_all().await?;
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(
        hash.eq_ignore_ascii_case(&found.sha256),
        "The download was damaged. Try again."
    );
    Ok(path)
}

/// Only opens the installer. If it goes ahead, Android closes the app itself.
pub async fn install(
    _: &AppHandle,
    _: &Found,
    path: PathBuf,
    _: impl Future<Output = ()>,
) -> Result<()> {
    phone::install(path.to_str().context("an odd path")?)
}
