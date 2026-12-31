//! Which servers help people find and reach each other.
//!
//! Neither kind can see or hear what's said, which is encrypted between the
//! people saying it. Without a choice, they're the ones that iroh's makers run.

use anyhow::{Context, Result, ensure};
use iroh::address_lookup::{PkarrPublisher, PkarrResolver};
use iroh::endpoint::{Builder, presets};
use iroh::{Endpoint, RelayMap, RelayMode, RelayUrl};
use std::sync::LazyLock;
use tokio::sync::watch;
use url::Url;

/// Empty for the usual ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Servers {
    /// Pass on what two devices can't send each other directly. Everyone can be
    /// reached through their own, whichever others use.
    pub relays: Vec<RelayUrl>,
    /// Knows where the device with a given id is. Only people who use the same
    /// one can find each other.
    pub lookup: Option<Url>,
}

/// One choice for the whole program, as every part of it goes on the network.
static CHOSEN: LazyLock<watch::Sender<Servers>> = LazyLock::new(Default::default);

impl Servers {
    /// Understands what a person would type.
    pub fn parse(relays: &[String], lookup: Option<&str>) -> Result<Self> {
        let relays = relays.iter().map(|r| r.trim()).filter(|r| !r.is_empty());
        let relays = relays.map(|r| Ok(server(r)?.into()));
        let lookup = lookup.map(str::trim).filter(|l| !l.is_empty());
        let lookup = lookup.map(|l| {
            let mut url = server(l)?;
            // Where iroh's own server has it.
            if url.path() == "/" {
                url.set_path("/pkarr");
            }
            anyhow::Ok(url)
        });
        Ok(Self {
            relays: relays.collect::<Result<_>>()?,
            lookup: lookup.transpose()?,
        })
    }

    /// Use these from now on. Whatever is connected already stays as it is.
    pub fn choose(self) {
        CHOSEN.send_if_modified(|now| {
            let changed = *now != self;
            *now = self;
            changed
        });
    }

    /// Learns of each new choice.
    pub fn watch() -> watch::Receiver<Self> {
        CHOSEN.subscribe()
    }
}

/// The address of a server. Without a scheme, it's a secure one.
pub fn server(typed: &str) -> Result<Url> {
    let typed = typed.trim();
    let full = match typed.contains("://") {
        true => typed.to_owned(),
        false => format!("https://{typed}"),
    };
    let url = Url::parse(&full).ok();
    let url = url.filter(|u| matches!(u.scheme(), "https" | "http") && u.has_host());
    let url = url.with_context(|| format!("“{typed}” isn’t a server’s address."))?;
    ensure!(
        url.username().is_empty() && url.password().is_none(),
        "A server’s address can’t have a password in it."
    );
    Ok(url)
}

/// An endpoint that's reachable from anywhere, by way of the chosen servers.
pub(crate) fn builder() -> Builder {
    let Servers { relays, lookup } = CHOSEN.borrow().clone();
    let builder = match lookup {
        None => Endpoint::builder(presets::N0),
        Some(url) => Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Default)
            .address_lookup(PkarrPublisher::builder(url.clone()))
            .address_lookup(PkarrResolver::builder(url)),
    };
    if relays.is_empty() {
        return builder;
    }
    builder.relay_mode(RelayMode::Custom(RelayMap::from_iter(relays)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_as_typed() {
        let typed = [
            " relay.example.com ".into(),
            "".into(),
            "http://10.0.0.2:3340".into(),
        ];
        let servers = Servers::parse(&typed, Some("dns.example.com")).unwrap();
        let relays: Vec<_> = servers.relays.iter().map(|r| r.to_string()).collect();
        assert_eq!(
            relays,
            ["https://relay.example.com/", "http://10.0.0.2:3340/"]
        );
        let lookup = servers.lookup.unwrap();
        assert_eq!(lookup.as_str(), "https://dns.example.com/pkarr");
        let own = Servers::parse(&[], Some("https://a.example/other")).unwrap();
        assert_eq!(own.lookup.unwrap().path(), "/other");
        assert_eq!(Servers::parse(&[], Some(" ")).unwrap(), Servers::default());
        for bad in [
            "ftp://a.example",
            "https://",
            "a b",
            "https://me:pw@a.example",
        ] {
            assert!(Servers::parse(&[bad.into()], None).is_err(), "{bad}");
        }
    }
}
