//! Rpc: request/response between participants for content actions.
//!
//! This is Wormhole's **Rpc** responsibility — stateless, request-scoped
//! messages a peer sends to another and waits for an answer. The motivating case
//! is a host **prompting a guest to change something**: "switch to your external
//! mic", "drop to 720p", "start recording". The guest's app surfaces the prompt
//! and answers [`Accepted`](PromptResponse::Accepted) or
//! [`Declined`](PromptResponse::Declined).
//!
//! Each call is one iroh bidirectional stream carrying a length-prefixed JSON
//! request and a length-prefixed JSON response, then closes. Like the other
//! transports it offers a production (`bind`, relay + discovery) and an offline
//! (`bind_local`) mode so it is loopback-testable.

use anyhow::{Result, anyhow};
use iroh::endpoint::presets;
use iroh::endpoint::{RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::Arc;

/// ALPN for the Spacetime prompt/RPC protocol.
pub const RPC_ALPN: &[u8] = b"spacetime/rpc/0";

/// A request a host sends to a guest to change something about their capture,
/// or to drive recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum Prompt {
    /// Please switch to the named audio input device.
    SwitchAudioDevice(String),
    /// Please switch to the named video input device.
    SwitchVideoDevice(String),
    /// Please set the capture resolution.
    SetResolution { width: u32, height: u32 },
    /// Please start recording.
    StartRecording,
    /// Please stop recording.
    StopRecording,
    /// A free-form message shown to the guest.
    Message(String),
}

/// A guest's answer to a [`Prompt`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum PromptResponse {
    Accepted,
    Declined,
    Error(String),
}

/// An endpoint that can send prompts to peers and serve incoming ones.
#[derive(Debug, Clone)]
pub struct RpcNode {
    endpoint: Endpoint,
    relay: bool,
}

impl RpcNode {
    /// Bind a production RPC node (relay + discovery).
    pub async fn bind() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::N0)
            .alpns(vec![RPC_ALPN.to_vec()])
            .bind()
            .await
            .map_err(|e| anyhow!("bind rpc endpoint: {e}"))?;
        Ok(Self {
            endpoint,
            relay: true,
        })
    }

    /// Bind an offline RPC node (loopback/LAN, no relay) — for tests.
    pub async fn bind_local() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal)
            .alpns(vec![RPC_ALPN.to_vec()])
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .map_err(|e| anyhow!("bind rpc endpoint: {e}"))?;
        Ok(Self {
            endpoint,
            relay: false,
        })
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// A dialable address for a peer to send prompts to.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        if self.relay {
            self.endpoint.online().await;
            Ok(self.endpoint.addr())
        } else {
            let port = self
                .endpoint
                .bound_sockets()
                .first()
                .map(|s| s.port())
                .ok_or_else(|| anyhow!("endpoint has no bound socket"))?;
            let sock = std::net::SocketAddr::new(std::net::Ipv4Addr::LOCALHOST.into(), port);
            Ok(EndpointAddr::new(self.id()).with_ip_addr(sock))
        }
    }

    /// Serve incoming prompts, answering each with `handler`. The handler is
    /// async so it can wait on a human decision (surface the prompt, await
    /// accept/decline) before responding. Runs until the endpoint closes.
    pub fn serve<F, Fut>(&self, handler: F) -> tokio::task::JoinHandle<()>
    where
        F: Fn(Prompt) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = PromptResponse> + Send + 'static,
    {
        let endpoint = self.endpoint.clone();
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let handler = handler.clone();
                tokio::spawn(async move {
                    if let Err(e) = answer_one(incoming, handler).await {
                        log::warn!("rpc connection ended: {e:#}");
                    }
                });
            }
        })
    }

    /// Send a prompt to `peer` and wait for their response.
    pub async fn send(&self, peer: EndpointAddr, prompt: &Prompt) -> Result<PromptResponse> {
        let conn = self
            .endpoint
            .connect(peer, RPC_ALPN)
            .await
            .map_err(|e| anyhow!("rpc connect: {e}"))?;
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| anyhow!("open_bi: {e}"))?;
        write_framed(&mut send, &serde_json::to_vec(prompt)?).await?;
        send.finish().map_err(|e| anyhow!("finish: {e}"))?;
        let bytes = read_framed(&mut recv)
            .await?
            .ok_or_else(|| anyhow!("no response"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

async fn answer_one<F, Fut>(incoming: iroh::endpoint::Incoming, handler: Arc<F>) -> Result<()>
where
    F: Fn(Prompt) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PromptResponse> + Send + 'static,
{
    let conn = incoming.await.map_err(|e| anyhow!("accept: {e}"))?;
    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| anyhow!("accept_bi: {e}"))?;
    let bytes = read_framed(&mut recv)
        .await?
        .ok_or_else(|| anyhow!("empty rpc request"))?;
    let prompt: Prompt = serde_json::from_slice(&bytes)?;
    let response = handler(prompt).await;
    write_framed(&mut send, &serde_json::to_vec(&response)?).await?;
    send.finish().map_err(|e| anyhow!("finish: {e}"))?;
    let _ = send.stopped().await;
    Ok(())
}

async fn write_framed(send: &mut SendStream, bytes: &[u8]) -> Result<()> {
    send.write_all(&(bytes.len() as u32).to_be_bytes()).await?;
    send.write_all(bytes).await?;
    Ok(())
}

/// Read a length-prefixed frame, or `None` on a clean end-of-stream.
async fn read_framed(recv: &mut RecvStream) -> Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    let mut filled = 0;
    while filled < 4 {
        match recv.read(&mut len_buf[filled..]).await? {
            None => {
                if filled == 0 {
                    return Ok(None);
                }
                return Err(anyhow!("stream ended mid-length"));
            }
            Some(n) => filled += n,
        }
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    let mut body = vec![0u8; len];
    recv.read_exact(&mut body)
        .await
        .map_err(|e| anyhow!("read body: {e}"))?;
    Ok(Some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn host_prompts_guest_and_gets_response() {
        // Guest serves prompts: accepts recording, declines everything else.
        let guest = RpcNode::bind_local().await.unwrap();
        let _server = guest.serve(|prompt| async move {
            match prompt {
                Prompt::StartRecording => PromptResponse::Accepted,
                _ => PromptResponse::Declined,
            }
        });
        let guest_addr = guest.addr().await.unwrap();

        let host = RpcNode::bind_local().await.unwrap();
        let accepted = host
            .send(guest_addr.clone(), &Prompt::StartRecording)
            .await
            .unwrap();
        assert_eq!(accepted, PromptResponse::Accepted);

        let declined = host
            .send(guest_addr, &Prompt::SwitchAudioDevice("USB Mic".into()))
            .await
            .unwrap();
        assert_eq!(declined, PromptResponse::Declined);
    }

    #[test]
    fn prompt_json_roundtrips() {
        let p = Prompt::SetResolution {
            width: 1280,
            height: 720,
        };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Prompt>(&json).unwrap(), p);
    }
}
