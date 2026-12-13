use crate::{Progress, wire};
use futures_util::{SinkExt, StreamExt};
use std::{env, time::Duration};
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;

fn endpoint(base: &str) -> Result<Url> {
    const INVALID: &str =
        "Set CODER_AGENT_URL to an HTTP(S) deployment URL without credentials, query or fragment.";
    let mut url = Url::parse(base).map_err(|_| INVALID)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID);
    }
    let scheme = match url.scheme() {
        "https" => "wss",
        "http" => "ws",
        _ => return Err(INVALID),
    };
    url.set_scheme(scheme).map_err(|_| INVALID)?;
    url.set_path("/api/v2/workspaceagents/me/rpc");
    // A non-agent role keeps reporting separate from workspace connectivity monitoring.
    url.set_query(Some("version=2.9&role=progress-reporter"));
    Ok(url)
}

fn required(name: &str, error: &'static str) -> Result<String> {
    env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or(error)
}

fn validate_uri(uri: &str) -> Result<()> {
    const INVALID: &str =
        "Supply an absolute http, https or file URI without credentials or whitespace.";
    let parsed = Url::parse(uri).map_err(|_| INVALID)?;
    // Coder receives the original input, so reject forms a browser parser repairs.
    let (_, rest) = uri.split_once(':').ok_or(INVALID)?;
    let target = rest.strip_prefix("//").ok_or(INVALID)?;
    let path = target.split(['?', '#']).next().unwrap_or_default();
    if !matches!(parsed.scheme(), "http" | "https" | "file")
        || path.is_empty()
        || (parsed.scheme() != "file" && path.starts_with('/'))
        || uri.contains('\\')
        || uri.split('%').skip(1).any(|s| {
            !s.as_bytes()
                .get(..2)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        })
        || uri.chars().any(|c| c.is_control() || c.is_whitespace())
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(INVALID);
    }
    Ok(())
}

pub async fn report(progress: Progress) -> Result<()> {
    if progress.message.trim().is_empty() || progress.message.len() > 160 {
        return Err("Supply a nonblank message of at most 160 UTF-8 bytes.");
    }
    let token = required("CODER_AGENT_TOKEN", "Missing CODER_AGENT_TOKEN.")?;
    let slug = required(
        "CODER_PROGRESS_APP_SLUG",
        "Missing CODER_PROGRESS_APP_SLUG.",
    )?;
    if progress.message.contains(&token)
        || slug.contains(&token)
        || progress
            .uri
            .as_deref()
            .is_some_and(|uri| uri.contains(&token))
    {
        return Err("Refusing to publish the agent credential.");
    }
    if let Some(uri) = &progress.uri {
        validate_uri(uri)?;
    }
    let url = endpoint(&required("CODER_AGENT_URL", "Missing CODER_AGENT_URL.")?)?;
    let payload = wire::request(slug, progress);
    timeout(Duration::from_secs(20), send(url, token, payload))
        .await
        .map_err(|_| "Coder timed out. Delivery uncertain, check before retrying.")?
}

async fn send(url: Url, token: String, payload: Vec<u8>) -> Result<()> {
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid Coder URL.")?;
    let mut header = tokio_tungstenite::tungstenite::http::HeaderValue::from_str(&token)
        .map_err(|_| "Invalid agent credential.")?;
    header.set_sensitive(true);
    request.headers_mut().insert("Coder-Session-Token", header);
    let config = WebSocketConfig::default()
        .max_message_size(Some(65536))
        .max_frame_size(Some(65536));
    let (mut socket, _) = connect_async_with_config(request, Some(config), false)
        .await
        .map_err(
            |_| "Coder RPC connection failed. Check URL, TLS, agent credential and API version.",
        )?;
    const LOST: &str = "Coder RPC disconnected before confirmation. Check status before retrying.";
    socket
        .send(Message::Binary(payload.into()))
        .await
        .map_err(|_| LOST)?;
    let mut response = wire::Response::default();
    while let Some(frame) = socket.next().await {
        match frame.map_err(|_| LOST)? {
            Message::Binary(bytes) => {
                if response.accept(&bytes)? {
                    let _ = socket.close(None).await;
                    return Ok(());
                }
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        }
    }
    Err(LOST)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_links() {
        for uri in [
            "https://example.org/pr/12?tab=files#diff",
            "http://localhost:3000",
            "file:///tmp/test%20results",
        ] {
            assert!(validate_uri(uri).is_ok());
        }
        for uri in [
            "",
            "relative",
            "javascript:alert(1)",
            "https://user:pass@example.org",
            "https://example.org/\n",
            "https://",
            "https:///missing-host",
            "https://example.org/%zz",
            "https:example.org/https://other",
        ] {
            assert!(validate_uri(uri).is_err());
        }
    }

    #[test]
    fn only_deployment_urls() {
        assert_eq!(
            endpoint("https://example.org:8080/").unwrap().as_str(),
            "wss://example.org:8080/api/v2/workspaceagents/me/rpc?version=2.9&role=progress-reporter"
        );
        for bad in [
            "https://user@example.org",
            "file:///tmp",
            "https://x/?key",
            "https://x/#fragment",
        ] {
            assert!(endpoint(bad).is_err());
        }
    }
}
