//! Plain HTTPS, for the little that isn't between people.

use anyhow::Result;
use reqwest::{Certificate, Client};
use std::time::Duration;

/// Trusts the same authorities everywhere. Android's own list can only be asked
/// through a library that has to be set up from Java, and fails otherwise.
pub fn client(patience: Duration) -> Result<Client> {
    client_for(patience, false)
}

/// [`client`], which may also reach servers without encryption if they're `plain`.
pub fn client_for(patience: Duration, plain: bool) -> Result<Client> {
    let trusted = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter();
    let trusted = trusted.map(|c| Certificate::from_der(c));
    let trusted = trusted.collect::<Result<Vec<_>, _>>()?;
    let client = Client::builder().tls_certs_only(trusted);
    Ok(client
        .https_only(!plain)
        .connect_timeout(patience)
        .read_timeout(patience)
        .build()?)
}
