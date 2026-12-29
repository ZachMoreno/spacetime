use anyhow::Result;
use arboard::Clipboard;
use std::sync::Mutex;

/// On Linux, what was copied is gone once this is dropped.
static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

pub fn copy(text: String) -> Result<()> {
    let mut clipboard = CLIPBOARD.lock().unwrap();
    let mut open = match clipboard.take() {
        Some(open) => open,
        None => Clipboard::new()?,
    };
    // Only kept if it works, so that the next try starts afresh.
    open.set_text(text)?;
    *clipboard = Some(open);
    Ok(())
}
