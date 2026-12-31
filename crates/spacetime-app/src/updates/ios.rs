use anyhow::Result;
use tauri::AppHandle;

pub enum Found {}
pub const POSSIBLE: bool = false;

pub fn installs() -> bool {
    false
}

pub fn version(found: &Found) -> String {
    match *found {}
}

pub async fn look(_: &AppHandle) -> Result<Option<Found>> {
    Ok(None)
}

pub async fn download(_: &AppHandle, found: &Found, _: impl Fn(u64, Option<u64>)) -> Result<()> {
    match *found {}
}

pub async fn install(
    _: &AppHandle,
    found: &Found,
    _: (),
    _: impl Future<Output = ()>,
) -> Result<()> {
    match *found {}
}
