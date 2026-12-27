//! Innertube transport for YouTube Music (WEB_REMIX + IOS_PRODUCER player) and
//! Google device OAuth.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{NcmError, NcmResult as Result};

pub(super) const WEB_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const PLAYER_VR_USER_AGENT: &str = "com.google.android.apps.youtube.vr.oculus/1.62.27 (Linux; U; Android 12; en_US; Quest 3 Build/SQ3A.220605.009.A1; Cronet/132.0.6834.83)";
const PLAYER_VR_CLIENT_VERSION: &str = "1.62.27";
const PLAYER_PRODUCER_USER_AGENT: &str =
    "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
const PLAYER_PRODUCER_CLIENT_VERSION: &str = "0.147.945";

#[derive(Clone, Copy)]
enum PlayerClient {
    IosProducer,
    AndroidVr,
}

const FALLBACK_API_KEY: &str = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30";
const FALLBACK_CLIENT_VERSION: &str = "1.20261213.16.00";

const OAUTH_CLIENT_ID: &str =
    "861556708454-d6dlm3lh05idd8npek18k6be8ba3oc68.apps.googleusercontent.com";
const OAUTH_CLIENT_SECRET: &str = "SboVhoG9s0rNafixCSGGKXAT";
const OAUTH_SCOPE: &str = "https://www.googleapis.com/auth/youtube";
const OAUTH_DEVICE_CODE_URL: &str = "https://www.youtube.com/o/oauth2/device/code";
const OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub(super) struct WebConfig {
    pub api_key: String,
    pub client_version: String,
    pub visitor_data: String,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            api_key: FALLBACK_API_KEY.to_string(),
            client_version: FALLBACK_CLIENT_VERSION.to_string(),
            visitor_data: String::new(),
        }
    }
}

pub(super) struct Innertube {
    http: reqwest::Client,
    proxy: Option<String>,
    config: parking_lot::RwLock<Option<WebConfig>>,
    bootstrap: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Innertube {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Innertube")
            .field("has_proxy", &self.proxy.is_some())
            .finish()
    }
}

impl Innertube {
    pub fn new(proxy: Option<String>) -> Self {
        let (http, proxy) = build_http_client(proxy);
        Self {
            http,
            proxy,
            config: parking_lot::RwLock::new(None),
            bootstrap: tokio::sync::Mutex::new(()),
        }
    }

    pub fn set_proxy(&mut self, proxy: Option<String>) -> Result<()> {
        if let Some(proxy_url) = proxy.as_deref() {
            reqwest::Proxy::all(proxy_url)?;
        }
        let (http, applied) = build_http_client(proxy);
        self.http = http;
        self.proxy = applied;
        Ok(())
    }

    /// Scrape the current WEB_REMIX API key, client version and visitor id.
    /// Falls back to known constants when the page layout changes.
    pub async fn config(&self) -> WebConfig {
        if let Some(config) = self.config.read().clone() {
            return config;
        }
        let _guard = self.bootstrap.lock().await;
        if let Some(config) = self.config.read().clone() {
            return config;
        }
        let fetched = match self.fetch_config().await {
            Ok(config) => config,
            Err(error) => {
                tracing::warn!(%error, "ytm_config_scrape_failed");
                WebConfig::default()
            }
        };
        *self.config.write() = Some(fetched.clone());
        fetched
    }

    async fn fetch_config(&self) -> Result<WebConfig> {
        let response = tokio::time::timeout(
            REQUEST_TIMEOUT,
            self.http
                .get("https://music.youtube.com/")
                .header(reqwest::header::USER_AGENT, WEB_USER_AGENT)
                .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
                .send(),
        )
        .await
        .map_err(|_| NcmError::Timeout {
            operation: "ytm_config",
        })?
        .map_err(NcmError::from)?;
        if !response.status().is_success() {
            return Err(NcmError::business("ytm config page rejected"));
        }
        let html = response.text().await.map_err(NcmError::from)?;
        let mut config = WebConfig::default();
        if let Some(value) = json_string_field(&html, "INNERTUBE_API_KEY") {
            config.api_key = value;
        }
        if let Some(value) = json_string_field(&html, "INNERTUBE_CLIENT_VERSION") {
            config.client_version = value;
        }
        if let Some(value) = json_string_field(&html, "VISITOR_DATA") {
            config.visitor_data = value;
        }
        if config.api_key.is_empty() {
            config.api_key = FALLBACK_API_KEY.to_string();
        }
        Ok(config)
    }

    fn web_context(config: &WebConfig) -> Map<String, Value> {
        let mut client = Map::new();
        client.insert("clientName".into(), json!("WEB_REMIX"));
        client.insert("clientVersion".into(), json!(config.client_version));
        client.insert("hl".into(), json!("en"));
        client.insert("gl".into(), json!("US"));
        if !config.visitor_data.is_empty() {
            client.insert("visitorData".into(), json!(config.visitor_data));
        }
        let mut context = Map::new();
        context.insert("client".into(), Value::Object(client));
        context
    }

    pub async fn web_post(
        &self,
        endpoint: &'static str,
        body: Value,
        auth: Option<&str>,
    ) -> Result<Value> {
        let config = self.config().await;
        let url = format!(
            "https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false&key={}",
            config.api_key
        );
        let mut payload = Map::new();
        payload.insert("context".into(), Value::Object(Self::web_context(&config)));
        if let Value::Object(fields) = body {
            for (key, value) in fields {
                payload.insert(key, value);
            }
        }
        let mut request = self
            .http
            .post(&url)
            .header(reqwest::header::USER_AGENT, WEB_USER_AGENT)
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", &config.client_version)
            .header(reqwest::header::ORIGIN, "https://music.youtube.com")
            .header(reqwest::header::REFERER, "https://music.youtube.com/");
        if !config.visitor_data.is_empty() {
            request = request.header("X-Goog-Visitor-Id", &config.visitor_data);
        }
        if let Some(token) = auth {
            request = request.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = tokio::time::timeout(
            REQUEST_TIMEOUT,
            request.json(&Value::Object(payload)).send(),
        )
        .await
        .map_err(|_| NcmError::Timeout {
            operation: endpoint,
        })?
        .map_err(NcmError::from)?;
        decode_response(endpoint, response, auth.is_some()).await
    }

    /// Player metadata and audio formats. Anonymous requests try the iOS
    /// producer client first: unlike IOS/ANDROID_VR it hands out media URLs
    /// that googlevideo serves past the first megabyte without a PO token. The
    /// VR client stays as a fallback. Both accept a bearer token when logged in.
    pub async fn player(&self, video_id: &str, auth: Option<&str>) -> Result<Value> {
        let primary = self
            .player_for(PlayerClient::IosProducer, video_id, auth)
            .await;
        if primary.as_ref().is_ok_and(is_playable) {
            return primary;
        }
        let fallback = self
            .player_for(PlayerClient::AndroidVr, video_id, auth)
            .await;
        match (primary, fallback) {
            (Ok(ios), Ok(vr)) => Ok(if is_playable(&vr) { vr } else { ios }),
            (Ok(ios), Err(_)) => Ok(ios),
            (Err(_), Ok(vr)) => Ok(vr),
            (Err(ios_error), Err(_)) => Err(ios_error),
        }
    }

    async fn player_for(
        &self,
        client: PlayerClient,
        video_id: &str,
        auth: Option<&str>,
    ) -> Result<Value> {
        let config = self.config().await;
        let url = format!(
            "https://music.youtube.com/youtubei/v1/player?prettyPrint=false&key={}",
            config.api_key
        );
        let PlayerRequest {
            body,
            user_agent,
            client_name,
            client_version,
            web_origin,
        } = build_player_request(client, video_id);
        let mut request = self
            .http
            .post(&url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("X-YouTube-Client-Name", client_name)
            .header("X-YouTube-Client-Version", client_version);
        if web_origin {
            request = request
                .header(reqwest::header::ORIGIN, "https://music.youtube.com")
                .header(reqwest::header::REFERER, "https://music.youtube.com/");
        }
        if let Some(token) = auth {
            request = request.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = tokio::time::timeout(REQUEST_TIMEOUT, request.json(&body).send())
            .await
            .map_err(|_| NcmError::Timeout {
                operation: "player",
            })?
            .map_err(NcmError::from)?;
        decode_response("player", response, auth.is_some()).await
    }

    async fn oauth_post(&self, url: &'static str, form: &str) -> Result<Value> {
        let response = tokio::time::timeout(
            REQUEST_TIMEOUT,
            self.http
                .post(url)
                .header(reqwest::header::USER_AGENT, WEB_USER_AGENT)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(form.to_string())
                .send(),
        )
        .await
        .map_err(|_| NcmError::Timeout { operation: "oauth" })?
        .map_err(NcmError::from)?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(NcmError::from)?;
        if status.as_u16() == 429 || status.as_u16() == 503 {
            return Err(NcmError::RateLimited);
        }
        // Google's OAuth endpoints report pending/expired as JSON with 4xx.
        serde_json::from_slice(&bytes).map_err(NcmError::from)
    }

    pub async fn oauth_device_code(&self) -> Result<Value> {
        let form = format!(
            "client_id={}&scope={}",
            encode_component(OAUTH_CLIENT_ID),
            encode_component(OAUTH_SCOPE)
        );
        self.oauth_post(OAUTH_DEVICE_CODE_URL, &form).await
    }

    pub async fn oauth_device_token(&self, device_code: &str) -> Result<Value> {
        let form = format!(
            "client_id={}&client_secret={}&grant_type={}&code={}",
            encode_component(OAUTH_CLIENT_ID),
            encode_component(OAUTH_CLIENT_SECRET),
            encode_component("http://oauth.net/grant_type/device/1.0"),
            encode_component(device_code)
        );
        self.oauth_post(OAUTH_TOKEN_URL, &form).await
    }

    pub async fn oauth_refresh(&self, refresh_token: &str) -> Result<Value> {
        let form = format!(
            "client_id={}&client_secret={}&grant_type=refresh_token&refresh_token={}",
            encode_component(OAUTH_CLIENT_ID),
            encode_component(OAUTH_CLIENT_SECRET),
            encode_component(refresh_token)
        );
        self.oauth_post(OAUTH_TOKEN_URL, &form).await
    }
}

struct PlayerRequest {
    body: Value,
    user_agent: &'static str,
    client_name: &'static str,
    client_version: &'static str,
    web_origin: bool,
}

fn build_player_request(client: PlayerClient, video_id: &str) -> PlayerRequest {
    let (client_json, user_agent, client_name, client_version, web_origin) = match client {
        PlayerClient::IosProducer => (
            json!({
                "clientName": "IOS_PRODUCER",
                "clientVersion": PLAYER_PRODUCER_CLIENT_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US",
            }),
            PLAYER_PRODUCER_USER_AGENT,
            "92",
            PLAYER_PRODUCER_CLIENT_VERSION,
            false,
        ),
        PlayerClient::AndroidVr => (
            json!({
                "clientName": "ANDROID_VR",
                "clientVersion": PLAYER_VR_CLIENT_VERSION,
                "deviceMake": "Oculus",
                "deviceModel": "Quest 3",
                "androidSdkVersion": 32,
                "osName": "Android",
                "osVersion": "12",
                "hl": "en",
                "gl": "US",
            }),
            PLAYER_VR_USER_AGENT,
            "28",
            PLAYER_VR_CLIENT_VERSION,
            true,
        ),
    };
    PlayerRequest {
        body: json!({
            "context": { "client": client_json },
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        }),
        user_agent,
        client_name,
        client_version,
        web_origin,
    }
}

fn is_playable(value: &Value) -> bool {
    value
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        == Some("OK")
}

fn build_http_client(proxy: Option<String>) -> (reqwest::Client, Option<String>) {
    let builder = || {
        reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
    };
    if let Some(proxy_url) = proxy.as_deref() {
        match reqwest::Proxy::all(proxy_url) {
            Ok(proxy) => match builder().proxy(proxy).build() {
                Ok(client) => return (client, proxy_url.to_string().into()),
                Err(error) => tracing::warn!(%error, "music proxy client build failed"),
            },
            Err(error) => tracing::warn!(%error, "music proxy url rejected"),
        }
    }
    let client = builder().build().unwrap_or_else(|_| reqwest::Client::new());
    (client, None)
}

async fn decode_response(
    operation: &'static str,
    response: reqwest::Response,
    authenticated: bool,
) -> Result<Value> {
    let status = response.status();
    if status.as_u16() == 429 || status.as_u16() == 503 {
        return Err(NcmError::RateLimited);
    }
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return if authenticated {
            Err(NcmError::Authentication(
                "music session token was rejected".to_string(),
            ))
        } else {
            Err(NcmError::business(format!(
                "music request `{operation}` was rejected (HTTP {})",
                status.as_u16()
            )))
        };
    }
    if !status.is_success() {
        return Err(NcmError::business(format!(
            "music request `{operation}` failed (HTTP {})",
            status.as_u16()
        )));
    }
    let bytes = response.bytes().await.map_err(NcmError::from)?;
    serde_json::from_slice(&bytes).map_err(NcmError::from)
}

/// Extract a JSON string field from the HTML config block without a regex
/// dependency. Handles simple unescaped values only, which is what the
/// Innertube bootstrap block contains.
fn json_string_field(html: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = html.find(&needle)? + needle.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let value = &rest[..end];
    (!value.is_empty()).then(|| value.to_string())
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub(super) fn unix_now() -> u64 {
    super::session::unix_now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_fields_are_extracted_from_bootstrap_html() {
        let html = r#"x,"INNERTUBE_API_KEY":"KEY123","INNERTUBE_CLIENT_VERSION":"1.2026","VISITOR_DATA":"Cgts"}"#;
        assert_eq!(
            json_string_field(html, "INNERTUBE_API_KEY").as_deref(),
            Some("KEY123")
        );
        assert_eq!(
            json_string_field(html, "INNERTUBE_CLIENT_VERSION").as_deref(),
            Some("1.2026")
        );
        assert_eq!(
            json_string_field(html, "VISITOR_DATA").as_deref(),
            Some("Cgts")
        );
        assert_eq!(json_string_field(html, "MISSING"), None);
    }

    #[test]
    fn form_encoding_escapes_oauth_urls() {
        assert_eq!(
            encode_component("http://oauth.net/grant_type/device/1.0"),
            "http%3A%2F%2Foauth.net%2Fgrant_type%2Fdevice%2F1.0"
        );
        assert_eq!(encode_component("a-b_c.d~"), "a-b_c.d~");
    }

    #[test]
    fn fallback_config_keeps_known_api_key() {
        let config = WebConfig::default();
        assert_eq!(config.api_key, FALLBACK_API_KEY);
        assert!(!config.client_version.is_empty());
    }

    #[test]
    fn player_request_uses_producer_client_identity() {
        let request = build_player_request(PlayerClient::IosProducer, "vid123");
        assert_eq!(request.client_name, "92");
        assert_eq!(request.client_version, "0.147.945");
        assert!(!request.web_origin);
        assert_eq!(request.body["videoId"], "vid123");
        assert_eq!(
            request.body["context"]["client"]["clientName"],
            "IOS_PRODUCER"
        );
        assert_eq!(
            request.body["context"]["client"]["clientVersion"],
            "0.147.945"
        );
    }

    #[test]
    fn playable_status_requires_ok() {
        assert!(is_playable(&json!({"playabilityStatus": {"status": "OK"}})));
        assert!(!is_playable(
            &json!({"playabilityStatus": {"status": "LOGIN_REQUIRED"}})
        ));
        assert!(!is_playable(&json!({})));
    }
}
