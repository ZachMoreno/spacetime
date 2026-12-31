//! People on servers of their own, run here for the occasion.

use iroh::{EndpointAddr, SecretKey};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use spacetime_wormhole::{Servers, bind_relayed, dialable};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ALPN: &[u8] = b"spacetime/test";

type Records = Arc<Mutex<HashMap<String, Vec<u8>>>>;

async fn relay() -> (String, Server) {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new(([127, 0, 0, 1], 0)));
    let server = Server::spawn(config).await.unwrap();
    (format!("http://{}", server.http_addr().unwrap()), server)
}

/// As much of an address lookup as there needs to be: what's put at a path can be
/// had from it.
async fn lookup() -> (String, Records) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let records = Records::default();
    let kept = records.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer(stream, kept.clone()));
        }
    });
    (url, records)
}

async fn answer(mut stream: TcpStream, records: Records) -> std::io::Result<()> {
    let mut asked = Vec::new();
    let head = loop {
        if stream.read_buf(&mut asked).await? == 0 {
            return Ok(());
        }
        if let Some(end) = asked.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let text = String::from_utf8_lossy(&asked[..head]).to_lowercase();
    let length = text.lines().find_map(|l| l.strip_prefix("content-length:"));
    let length: usize = length.map_or(0, |l| l.trim().parse().unwrap());
    while asked.len() < head + length {
        stream.read_buf(&mut asked).await?;
    }
    let path = text.split(' ').nth(1).unwrap().to_owned();
    let (status, body) = if text.starts_with("put") {
        let body = asked[head..].to_vec();
        records.lock().unwrap().insert(path, body);
        ("204 No Content", Vec::new())
    } else {
        match records.lock().unwrap().get(&path).cloned() {
            Some(body) => ("200 OK", body),
            None => ("404 Not Found", Vec::new()),
        }
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&body).await
}

#[tokio::test(flavor = "multi_thread")]
async fn people_on_different_relays_find_each_other() {
    let (ones, _one) = relay().await;
    let (others, _other) = relay().await;
    let (lookup, records) = lookup().await;

    let mut choices = Servers::watch();
    choices.mark_unchanged();
    Servers::parse(std::slice::from_ref(&ones), Some(&lookup))
        .unwrap()
        .choose();
    assert!(choices.has_changed().unwrap());
    let host = bind_relayed(SecretKey::generate(), vec![ALPN.to_vec()], false);
    let host = host.await.unwrap();
    let addr = dialable(&host, false).await.unwrap();
    let on: Vec<_> = addr.relay_urls().map(|r| r.to_string()).collect();
    assert_eq!(on, [format!("{ones}/")]);

    Servers::parse(&[others], Some(&lookup)).unwrap().choose();
    let guest = bind_relayed(SecretKey::generate(), Vec::new(), false);
    let guest = guest.await.unwrap();
    // The host says where it is a moment after it's there.
    tokio::time::timeout(Duration::from_secs(10), async {
        while records.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("nothing was put in the lookup");
    let answering = tokio::spawn({
        let host = host.clone();
        async move { host.accept().await.unwrap().await.unwrap().remote_id() }
    });
    // By nothing but its id, as with an invite code.
    let asking = guest.connect(EndpointAddr::new(host.id()), ALPN);
    let _conn = tokio::time::timeout(Duration::from_secs(20), asking)
        .await
        .expect("never found")
        .unwrap();
    assert_eq!(answering.await.unwrap(), guest.id());
}
