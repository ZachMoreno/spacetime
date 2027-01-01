//! The servers someone has chosen in place of the usual ones, kept between runs.
//!
//! Where updates come from isn't among them: that would be a way to be given
//! someone else's app.

use crate::web;
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use spacetime_wormhole::servers::{Servers, server};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

const FILE: &str = "servers.json";
/// What passes rings on to phones. See `relay/`.
const RING_URL: &str = "https://us-central1-spacetime-da5c3.cloudfunctions.net/ring";
/// What looks after handles. See `relay/`.
const DIRECTORY_URL: &str = "https://us-central1-spacetime-da5c3.cloudfunctions.net/directory";
/// For the directory to answer, which may have to start first.
const DIRECTORY_PATIENCE: Duration = Duration::from_secs(20);
/// For a server to show that it's there.
const PATIENCE: Duration = Duration::from_secs(6);

/// As typed, but for tidying. Empty for the usual ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    relays: Vec<String>,
    lookup: Option<String>,
    ring: Option<String>,
    directory: Option<String>,
}

impl Chosen {
    fn network(&self) -> Result<Servers> {
        Servers::parse(&self.relays, self.lookup.as_deref())
    }

    fn tidy(self) -> Result<Self> {
        let Servers { relays, lookup } = self.network()?;
        let ring = self.ring.filter(|r| !r.trim().is_empty());
        let ring = ring.map(|r| {
            let url = server(&r)?;
            // It's told which phone to ring.
            ensure!(url.scheme() == "https", "Ringing needs an https address.");
            Ok(url.to_string())
        });
        let directory = self.directory.filter(|d| !d.trim().is_empty());
        let directory = directory.map(|d| {
            let url = server(&d)?;
            // It sees who asks whom. On this computer there's nobody in between.
            let here = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
            ensure!(
                url.scheme() == "https" || here,
                "Handles need an https address."
            );
            Ok(url.to_string())
        });
        Ok(Self {
            relays: relays.iter().map(|r| r.to_string()).collect(),
            lookup: lookup.map(|l| l.to_string()),
            ring: ring.transpose()?,
            directory: directory.transpose()?,
        })
    }

    /// Whether each of them answers.
    async fn try_out(&self) -> Result<()> {
        let client = web::client_for(PATIENCE, true)?;
        let ask = async |url: &str, path: &str| {
            let url = server(url)?;
            let host = url.host_str().unwrap_or_default().to_owned();
            let asked = client.get(url.join(path)?).timeout(PATIENCE).send().await;
            // Not with its reasons, which are of no use to most.
            asked.map_err(|_| anyhow!("Couldn’t reach {host}."))
        };
        for relay in &self.relays {
            let answer = ask(relay, "/ping").await?;
            ensure!(
                answer.status().is_success(),
                "{} doesn’t seem to be a relay.",
                server(relay)?.host_str().unwrap_or_default()
            );
        }
        for other in [&self.lookup, &self.ring, &self.directory]
            .into_iter()
            .flatten()
        {
            ask(other, "").await?;
        }
        Ok(())
    }
}

pub struct ServerChoice {
    path: PathBuf,
    now: Mutex<Chosen>,
}

impl ServerChoice {
    /// Before anything goes on the network. `config` is where settings are kept.
    pub fn open(config: &Path) -> Self {
        let path = config.join(FILE);
        let read = || {
            let Ok(json) = std::fs::read(&path) else {
                return Ok(Chosen::default());
            };
            let chosen = serde_json::from_slice::<Chosen>(&json)?.tidy()?;
            chosen.network()?.choose();
            anyhow::Ok(chosen)
        };
        let now = read().unwrap_or_else(|e| {
            log::error!("using the usual servers: {e:#}");
            Chosen::default()
        });
        Self {
            path,
            now: Mutex::new(now),
        }
    }

    /// Where to ask for phones to be rung.
    pub fn ring(&self) -> String {
        let chosen = self.now.lock().unwrap().ring.clone();
        chosen.unwrap_or_else(|| RING_URL.into())
    }

    fn directory(&self) -> String {
        let chosen = self.now.lock().unwrap().directory.clone();
        chosen.unwrap_or_else(|| DIRECTORY_URL.into())
    }

    fn choose(&self, chosen: Chosen) -> Result<()> {
        let network = chosen.network()?;
        let keep = || {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&self.path, serde_json::to_vec_pretty(&chosen)?)?;
            anyhow::Ok(())
        };
        keep().context("Couldn’t save that")?;
        *self.now.lock().unwrap() = chosen;
        network.choose();
        Ok(())
    }
}

/// Sends what the account asks to whichever directory is chosen by then.
pub fn directory(app: AppHandle) -> spacetime_identity::Directory {
    std::sync::Arc::new(move |body| {
        let url = app.state::<ServerChoice>().directory();
        Box::pin(async move {
            let client = web::client_for(DIRECTORY_PATIENCE, true)?;
            let asked = client.post(url).header("content-type", "application/json");
            let answer = asked.body(body).timeout(DIRECTORY_PATIENCE).send().await?;
            Ok((answer.status().as_u16(), answer.text().await?))
        })
    })
}

#[tauri::command]
pub async fn servers(choice: State<'_, ServerChoice>) -> Result<Chosen, String> {
    Ok(choice.now.lock().unwrap().clone())
}

/// `unseen` to use them even if they can't be reached just now.
#[tauri::command]
pub async fn choose_servers(
    servers: Chosen,
    unseen: bool,
    choice: State<'_, ServerChoice>,
) -> Result<Chosen, String> {
    let chosen = async {
        let chosen = servers.tidy()?;
        if !unseen {
            chosen.try_out().await?;
        }
        choice.choose(chosen.clone())?;
        anyhow::Ok(chosen)
    };
    chosen.await.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_and_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("new");
        let choice = ServerChoice::open(&config);
        assert_eq!(choice.ring(), RING_URL);
        let typed = Chosen {
            relays: vec!["relay.example.com".into()],
            lookup: Some(" ".into()),
            ring: Some("ring.example.com/ring".into()),
            directory: Some("http://127.0.0.1:8493".into()),
        };
        choice.choose(typed.tidy().unwrap()).unwrap();
        let again = ServerChoice::open(&config);
        assert_eq!(again.ring(), "https://ring.example.com/ring");
        assert_eq!(again.directory(), "http://127.0.0.1:8493/");
        let now = again.now.lock().unwrap().clone();
        assert_eq!(now.relays, ["https://relay.example.com/"]);
        assert_eq!(now.lookup, None);
        again.choose(Chosen::default()).unwrap();
        assert_eq!(ServerChoice::open(&config).ring(), RING_URL);
        // Nobody should be kept out by a file they can't mend.
        std::fs::write(config.join(FILE), "{\"relays\":[\"ftp://x\"]}").unwrap();
        assert_eq!(ServerChoice::open(&config).ring(), RING_URL);
    }

    #[test]
    fn phones_are_only_named_in_private() {
        let plain = || Some("http://ring.example.com".into());
        let ring = Chosen {
            ring: plain(),
            ..Default::default()
        };
        let directory = Chosen {
            directory: plain(),
            ..Default::default()
        };
        assert!(ring.tidy().is_err() && directory.tidy().is_err());
    }
}
