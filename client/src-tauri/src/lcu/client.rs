//! HTTPS REST + WAMP websocket connections to the local League client.
//!
//! Both the LCU (random port) and the Live Client Data API (port 2999) serve a
//! self-signed Riot certificate on 127.0.0.1. Certificate checks are disabled
//! for these loopback-only clients and nowhere else.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde::de::DeserializeOwned;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::lockfile::LcuCredentials;

pub type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Loopback HTTPS client that accepts Riot's self-signed certificate.
pub fn loopback_http(auth: Option<&str>) -> reqwest::Result<reqwest::Client> {
    let mut headers = HeaderMap::new();
    if let Some(a) = auth {
        if let Ok(v) = HeaderValue::from_str(a) {
            headers.insert(AUTHORIZATION, v);
        }
    }
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .default_headers(headers)
        .timeout(Duration::from_secs(5))
        .no_proxy()
        .build()
}

#[derive(Clone)]
pub struct LcuClient {
    http: reqwest::Client,
    creds: LcuCredentials,
}

#[derive(Debug, thiserror::Error)]
pub enum LcuError {
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("websocket: {0}")]
    Ws(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("tls: {0}")]
    Tls(#[from] native_tls::Error),
    #[error("not found")]
    NotFound,
    #[error("{0}: {1}")]
    Status(u16, String),
}

impl LcuClient {
    pub fn new(creds: LcuCredentials) -> Result<Self, LcuError> {
        Ok(Self {
            http: loopback_http(Some(&creds.auth_header()))?,
            creds,
        })
    }

    /// GET a JSON endpoint. 404 (e.g. no champ select right now) maps to `NotFound`.
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, LcuError> {
        let resp = self
            .http
            .get(format!("{}{}", self.creds.base_url(), path))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(LcuError::NotFound);
        }
        Ok(resp.error_for_status()?.json::<T>().await?)
    }

    /// Send a JSON request (POST/PUT/PATCH/DELETE). Only used for user-clicked
    /// imports (rune page, spells, item set), never automatically.
    pub async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<Option<serde_json::Value>, LcuError> {
        let mut req = self.http.request(method, format!("{}{}", self.creds.base_url(), path));
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_owned))
                .unwrap_or(text);
            return Err(LcuError::Status(status.as_u16(), msg));
        }
        Ok(serde_json::from_str(&text).ok())
    }

    /// Open the WAMP websocket (subprotocol `wamp`).
    pub async fn connect_ws(&self) -> Result<WsStream, LcuError> {
        let mut req = self.creds.ws_url().into_client_request()?;
        let h = req.headers_mut();
        h.insert(
            "Authorization",
            self.creds.auth_header().parse().expect("ascii header"),
        );
        h.insert("Sec-WebSocket-Protocol", "wamp".parse().expect("ascii header"));
        let tls = native_tls::TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .build()?;
        let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(
            req,
            None,
            false,
            Some(tokio_tungstenite::Connector::NativeTls(tls)),
        )
        .await?;
        Ok(ws)
    }
}

/// WAMP SUBSCRIBE frame for an LCU endpoint path, e.g. `/lol-gameflow/v1/gameflow-phase`
/// becomes `[5, "OnJsonApiEvent_lol-gameflow_v1_gameflow-phase"]`.
pub fn subscribe_frame(path: &str) -> String {
    let topic = format!("OnJsonApiEvent{}", path.replace('/', "_"));
    serde_json::json!([5, topic]).to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn subscribe_topic() {
        assert_eq!(
            super::subscribe_frame("/lol-champ-select/v1/session"),
            r#"[5,"OnJsonApiEvent_lol-champ-select_v1_session"]"#
        );
    }
}
