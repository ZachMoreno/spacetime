//! People's own pages, and where their links lead.

use crate::{Reply, reply};
use anyhow::{Result, ensure};
use reqwest::Url;
use spacetime_identity::{Account, Profile, Shown};
use tauri::State;

#[tauri::command]
pub async fn page(account: State<'_, Account>) -> Reply<Profile> {
    reply(account.page())
}

#[tauri::command]
pub async fn save_page(page: Profile, account: State<'_, Account>) -> Reply {
    reply(account.set_page(page))
}

/// Take in what was changed in an editor. Asked for while the page is on screen.
#[tauri::command]
pub async fn refresh_page(account: State<'_, Account>) -> Reply {
    reply(account.refresh_page())
}

#[tauri::command]
pub async fn friends_page(person: String, account: State<'_, Account>) -> Reply<Shown> {
    reply(account.page_of(&person))
}

/// Whether we may be on friends' Top 8s.
#[tauri::command]
pub async fn set_listed(yes: bool, account: State<'_, Account>) -> Reply {
    reply(account.set_listed(yes))
}

/// Show the files of our own page, to open in any editor.
#[tauri::command]
pub async fn show_page_files(account: State<'_, Account>) -> Reply {
    #[cfg(desktop)]
    return reply(
        account
            .page_folder()
            .and_then(|folder| open(folder.as_os_str())),
    );
    #[cfg(mobile)]
    {
        let _ = account;
        Err("Phones have nothing to open it with.".into())
    }
}

/// Open a link from someone's page in the browser.
#[tauri::command]
pub async fn open_link(url: String) -> Reply {
    let url = reply(web_link(&url))?;
    #[cfg(desktop)]
    return reply(open(url.as_str().as_ref()));
    #[cfg(mobile)]
    return reply(crate::phone::open(url.as_str()));
}

/// Nothing but the web: other links can start programs.
fn web_link(url: &str) -> Result<Url> {
    let url = Url::parse(url)?;
    let web = matches!(url.scheme(), "http" | "https");
    ensure!(web, "that isn't a link to the web");
    Ok(url)
}

/// With whatever the system opens it with. None of these go through a shell.
#[cfg(desktop)]
fn open(what: &std::ffi::OsStr) -> Result<()> {
    use std::process::Command;
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    let mut opening = command.arg(what).spawn()?;
    // Nobody else would notice that it's done.
    std::thread::spawn(move || opening.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::web_link;

    #[test]
    fn only_the_web_is_opened() {
        let opened = |url| web_link(url).ok().map(String::from);
        assert_eq!(
            opened("https://example.com/a?b=c d").as_deref(),
            Some("https://example.com/a?b=c%20d")
        );
        for wrong in ["file:///etc/passwd", "javascript:1", "-h", "tel:1", ""] {
            assert_eq!(opened(wrong), None, "{wrong}");
        }
    }
}
