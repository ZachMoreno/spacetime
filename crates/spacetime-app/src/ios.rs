//! What iPhones do differently: permissions, their cameras, and sharing the
//! sound hardware with phone calls. The other half is `ios/phone.m`.

use anyhow::Result;
use spacetime_session::{CameraName, CameraSystem};
use std::ffi::{CStr, CString, c_char, c_int};
use std::io::{PipeReader, PipeWriter};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::path::Path;
use std::sync::OnceLock;
use tokio::sync::watch;

unsafe extern "C" {
    fn spacetime_phone_start(resumed: extern "C" fn());
    fn spacetime_phone_request_permissions(answered: extern "C" fn());
    fn spacetime_phone_cameras() -> *mut c_char;
    safe fn spacetime_phone_open_camera(index: c_int, output: c_int, commands: c_int);
    fn spacetime_phone_copy(text: *const c_char);
    fn spacetime_phone_open(url: *const c_char);
    fn spacetime_phone_keep_from_backup(folder: *const c_char);
    safe fn spacetime_phone_in_session(yes: bool);
    fn free(memory: *mut c_char);
}

/// Whether the user has answered the permission requests, either way.
static ANSWERED: OnceLock<watch::Sender<bool>> = OnceLock::new();

fn answered() -> &'static watch::Sender<bool> {
    ANSWERED.get_or_init(|| watch::Sender::new(false))
}

extern "C" fn permissions_answered() {
    answered().send_replace(true);
}

extern "C" fn audio_resumed() {
    spacetime_session::restart_audio();
}

/// Install lifecycle observers; ask for permissions later, once the webview
/// has loaded and asks to open its first devices.
pub fn start() {
    // Safety: the callback lives forever and can be called from any thread.
    unsafe { spacetime_phone_start(audio_resumed) }
}

/// Wait for the user to answer the permission requests. Opening a device any
/// earlier would fail.
pub async fn permissions() {
    static REQUESTED: OnceLock<()> = OnceLock::new();
    REQUESTED.get_or_init(|| {
        // Safety: the callback lives forever; the native code dispatches to
        // the main thread and waits for an active application scene.
        unsafe { spacetime_phone_request_permissions(permissions_answered) }
    });
    let _ = answered().subscribe().wait_for(|done| *done).await;
}

/// Keep the screen on, since the camera stops without it.
pub fn in_session(yes: bool) {
    spacetime_phone_in_session(yes);
}

/// Open a link in the browser.
pub fn open(url: &str) -> Result<()> {
    let url = CString::new(url)?;
    // Safety: it's copied before this returns.
    unsafe { spacetime_phone_open(url.as_ptr()) };
    Ok(())
}

/// Put `text` on the clipboard.
pub fn copy(text: &str) -> Result<()> {
    let text = CString::new(text)?;
    // Safety: it's copied before this returns.
    unsafe { spacetime_phone_copy(text.as_ptr()) };
    Ok(())
}

/// Leave `folder` out of backups. A device's key is its own, so it mustn't turn up
/// on another one. On Android, the manifest does this.
pub fn keep_from_backup(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let folder = CString::new(folder.as_os_str().as_encoded_bytes())?;
    // Safety: it's only read before this returns.
    unsafe { spacetime_phone_keep_from_backup(folder.as_ptr()) };
    Ok(())
}

#[derive(Debug)]
pub struct PhoneCameras;

impl CameraSystem for PhoneCameras {
    fn list(&self) -> Vec<CameraName> {
        // Safety: the string is ours, and nothing else frees it.
        let names = unsafe {
            let names = spacetime_phone_cameras();
            if names.is_null() {
                return Vec::new();
            }
            let copied = CStr::from_ptr(names).to_string_lossy().into_owned();
            free(names);
            copied
        };
        // One per line, in the order they're numbered.
        (0..)
            .zip(names.lines())
            .map(|(index, name)| CameraName {
                index,
                name: name.into(),
            })
            .collect()
    }

    fn open(
        &self,
        index: Option<u32>,
        output: PipeWriter,
        commands: PipeReader,
    ) -> Result<(), String> {
        let (output, commands) = (OwnedFd::from(output), OwnedFd::from(commands));
        // The other side owns and closes these from here on.
        spacetime_phone_open_camera(
            index.map_or(-1, |i| i as c_int),
            output.into_raw_fd(),
            commands.into_raw_fd(),
        );
        Ok(())
    }
}

/// On a simulator, whose camera is made up but whose encoder is real:
/// `cargo test -p spacetime-app --lib --target aarch64-apple-ios-sim`.
#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_session::Camera;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Of the pictures in a recording, before they're turned.
    fn recorded_size(header: &[u8]) -> (u16, u16) {
        let at = header.windows(4).position(|w| w == b"avc1").unwrap() + 28;
        let short = |i| u16::from_be_bytes([header[i], header[i + 1]]);
        (short(at), short(at + 2))
    }

    /// As on an iPhone 17. These were once squeezed into a wide recording.
    #[test]
    fn a_camera_that_stands_upright_records_upright() {
        let (tx, pictures) = mpsc::channel();
        let show = move |p| drop(tx.send(p));
        let camera = Camera::open_builtin(&PhoneCameras, Some(1), show).unwrap();
        let picture = pictures.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((picture.width, picture.height), (360, 640));

        let (tx, file) = mpsc::channel();
        let handle = camera
            .source()
            .start(Box::new(move |bytes| drop(tx.send(bytes))))
            .unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        handle.stop();
        let file: Vec<Vec<u8>> = file.iter().collect();
        assert!(file.len() >= 3, "{} pieces", file.len());
        assert_eq!(recorded_size(&file[0]), (1080, 1920));
        assert_eq!(camera.failure(), None);
    }

    #[test]
    fn the_camera_shows_and_records_twice() {
        assert_eq!(PhoneCameras.list().len(), 1);
        let (tx, pictures) = mpsc::channel();
        let show = move |p| drop(tx.send(p));
        let camera = Camera::open_builtin(&PhoneCameras, None, show).unwrap();
        let picture = pictures.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((picture.width, picture.height), (360, 640));

        for take in 0..2 {
            let (tx, file) = mpsc::channel();
            let handle = camera
                .source()
                .start(Box::new(move |bytes| drop(tx.send(bytes))))
                .unwrap();
            std::thread::sleep(Duration::from_millis(2500));
            handle.stop();
            let file: Vec<Vec<u8>> = file.iter().collect();
            assert!(file.len() >= 3, "take {take}: {} pieces", file.len());
            assert_eq!(&file[0][4..8], b"ftyp");
            assert_eq!(recorded_size(&file[0]), (1920, 1080));
            assert!(file[1..].iter().all(|piece| &piece[4..8] == b"moof"));
        }
        assert_eq!(camera.failure(), None);
        while pictures.try_recv().is_ok() {}
        pictures.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(Camera::open_builtin(&PhoneCameras, Some(9), |_| {}).is_err());
    }
}
