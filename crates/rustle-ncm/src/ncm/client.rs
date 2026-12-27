use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use parking_lot::RwLock;
use serde_json::{Value, json};

use super::mapper::{self, IdRegistry, TrackCache};
use super::models::*;
use super::session::{PendingLogin, SessionState, unix_now};
use super::ytm::Innertube;
use super::{NcmError, NcmResult as Result, PRIVATE_RADAR_PLAYLIST_ID};

const COOKIE_FILE: &str = "cookies.json";
const ID_MAP_FILE: &str = "ytm_ids.json";
const DEFAULT_QUALITY: u32 = 2;
const IMAGE_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const IMAGE_DOWNLOAD_ATTEMPTS: usize = 2;
const PLAYLIST_MAX_PAGES: usize = 40;
const SEARCH_MAX_PAGES: usize = 40;
const RADAR_KEY: &str = "__private_radar__";

const SEARCH_PARAM_SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
const SEARCH_PARAM_ALBUMS: &str = "EgWKAQIYAWoKEAkQBRAKEAMQBA==";
const SEARCH_PARAM_ARTISTS: &str = "EgWKAQIgAWoKEAkQBRAKEAMQBA==";
const SEARCH_PARAM_PLAYLISTS: &str = "EgWKAQIoAWoKEAkQBRAKEAMQBA==";
const SEARCH_PARAM_VIDEOS: &str = "EgWKAQIQAWoKEAkQBRAKEAMQBA==";

const POOL_MAX_CATEGORIES: usize = 8;

fn search_params(search_type: SearchType) -> Option<&'static str> {
    match search_type {
        SearchType::Songs => Some(SEARCH_PARAM_SONGS),
        SearchType::Albums => Some(SEARCH_PARAM_ALBUMS),
        SearchType::Artists => Some(SEARCH_PARAM_ARTISTS),
        SearchType::Playlists => Some(SEARCH_PARAM_PLAYLISTS),
        SearchType::Videos => Some(SEARCH_PARAM_VIDEOS),
        SearchType::Radios => None,
    }
}

fn has_supported_image_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"BM")
}

#[derive(Clone)]
pub struct NcmClient {
    http: Arc<RwLock<Arc<Innertube>>>,
    session: Arc<RwLock<SessionState>>,
    session_path: Arc<PathBuf>,
    ids: Arc<RwLock<IdRegistry>>,
    cache: Arc<RwLock<TrackCache>>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
    proxy: Arc<RwLock<Option<String>>>,
    quality: Arc<AtomicU32>,
    overseas_compatibility: Arc<AtomicBool>,
}

impl std::fmt::Debug for NcmClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NcmClient")
            .field("session", &*self.session.read())
            .field("has_proxy", &self.proxy.read().is_some())
            .finish()
    }
}

impl Default for NcmClient {
    fn default() -> Self {
        Self::new()
    }
}

impl NcmClient {
    pub fn new() -> Self {
        Self::from_cookie_and_proxy(None, None)
    }

    pub fn with_proxy(proxy_url: Option<String>) -> Self {
        Self::from_cookie_and_proxy(None, proxy_url)
    }

    pub fn from_cookie(cookie: String) -> Self {
        Self::from_cookie_and_proxy(Some(cookie), None)
    }

    pub fn from_cookie_with_proxy(cookie: String, proxy_url: Option<String>) -> Self {
        Self::from_cookie_and_proxy(Some(cookie), proxy_url)
    }

    fn from_cookie_and_proxy(cookie: Option<String>, proxy: Option<String>) -> Self {
        let data_dir = Self::data_dir();
        Self::from_session_and_proxy(
            SessionState::new(cookie),
            proxy,
            data_dir.join(COOKIE_FILE),
            data_dir.join(ID_MAP_FILE),
        )
    }

    fn from_session_and_proxy(
        session: SessionState,
        proxy: Option<String>,
        session_path: PathBuf,
        ids_path: PathBuf,
    ) -> Self {
        let ids = IdRegistry::load(&ids_path);
        Self {
            http: Arc::new(RwLock::new(Arc::new(Innertube::new(proxy.clone())))),
            session: Arc::new(RwLock::new(session)),
            session_path: Arc::new(session_path),
            ids: Arc::new(RwLock::new(ids)),
            cache: Arc::new(RwLock::new(TrackCache::new())),
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            proxy: Arc::new(RwLock::new(proxy)),
            quality: Arc::new(AtomicU32::new(DEFAULT_QUALITY)),
            overseas_compatibility: Arc::new(AtomicBool::new(false)),
        }
    }

    fn data_dir() -> PathBuf {
        directories::ProjectDirs::from("life", "fxs", "rustle")
            .map(|dirs| dirs.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn cache_dir() -> PathBuf {
        directories::ProjectDirs::from("life", "fxs", "rustle")
            .map(|dirs| dirs.cache_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("~/.cache/rustle"))
    }

    pub fn cookie_file_path() -> PathBuf {
        let data_dir = Self::data_dir();
        std::fs::create_dir_all(&data_dir).ok();
        data_dir.join(COOKIE_FILE)
    }

    pub fn from_session_file_with_proxy(proxy: Option<String>) -> Result<Option<Self>> {
        let data_dir = Self::data_dir();
        Self::from_session_path_with_proxy(
            data_dir.join(COOKIE_FILE),
            proxy,
            data_dir.join(ID_MAP_FILE),
        )
    }

    fn from_session_path_with_proxy(
        path: PathBuf,
        proxy: Option<String>,
        ids_path: PathBuf,
    ) -> Result<Option<Self>> {
        let Some(session) = SessionState::load(&path)? else {
            return Ok(None);
        };
        session.save(&path)?;
        Ok(Some(Self::from_session_and_proxy(
            session, proxy, path, ids_path,
        )))
    }

    pub fn has_authenticated_session(&self) -> bool {
        self.session.read().has_login()
    }

    pub fn save_cookie_to_file(&self) {
        if let Err(error) = self.save_session() {
            tracing::error!(
                error_code = %error.code().as_str(),
                "ncm_session_save_failed"
            );
        }
    }

    pub fn set_proxy(&mut self, proxy: String) -> Result<()> {
        let mut innertube = Innertube::new(None);
        innertube.set_proxy(Some(proxy.clone()))?;
        *self.http.write() = Arc::new(innertube);
        *self.proxy.write() = Some(proxy);
        Ok(())
    }

    pub fn clear_proxy(&mut self) {
        *self.http.write() = Arc::new(Innertube::new(None));
        *self.proxy.write() = None;
    }

    /// Compatibility setting; YouTube Music uses its own regional selection.
    pub fn set_overseas_compatibility(&self, enabled: bool) {
        self.overseas_compatibility
            .store(enabled, Ordering::Relaxed);
    }

    pub fn set_quality(&self, quality: u32) {
        self.quality.store(quality, Ordering::Relaxed);
        tracing::info!(
            "Music quality set to: {} ({})",
            quality,
            Self::quality_to_level(quality)
        );
    }

    pub fn quality(&self) -> u32 {
        self.quality.load(Ordering::Relaxed)
    }

    fn quality_to_level(quality: u32) -> &'static str {
        match quality {
            0 => "standard",
            1 => "higher",
            2 => "exhigh",
            3 => "lossless",
            4 => "hires",
            5 => "jyeffect",
            6 => "sky",
            7 => "dolby",
            8 => "jymaster",
            _ => "invalid",
        }
    }

    pub fn current_quality_level(&self) -> NcmQualityLevel {
        NcmQualityLevel::from_api_rate(self.quality())
            .expect("NCM quality setting must be one of the canonical API rates")
    }

    fn innertube(&self) -> Arc<Innertube> {
        self.http.read().clone()
    }

    fn persist_ids(&self) {
        if let Err(error) = self.ids.write().persist() {
            tracing::warn!(%error, "ytm_id_map_save_failed");
        }
    }

    fn save_session(&self) -> Result<()> {
        self.session.read().save(&self.session_path)
    }

    fn reload_session_from_disk_if_login(&self) {
        if let Ok(Some(disk)) = SessionState::load(&self.session_path)
            && disk.has_login()
        {
            *self.session.write() = disk;
        }
    }

    /// Returns a bearer token when logged in, refreshing it if near expiry.
    async fn access_token(&self) -> Result<Option<String>> {
        if !self.session.read().has_login() {
            self.reload_session_from_disk_if_login();
        }
        if !self.session.read().has_login() {
            return Ok(None);
        }
        Ok(Some(self.ensure_fresh_token().await?))
    }

    async fn ensure_fresh_token(&self) -> Result<String> {
        let needs = {
            let session = self.session.read();
            session.access_token().is_empty() || session.needs_refresh(unix_now())
        };
        if !needs {
            return Ok(self.session.read().access_token().to_string());
        }
        let _guard = self.refresh_lock.lock().await;
        let (needs, refresh_token) = {
            let session = self.session.read();
            (
                session.access_token().is_empty() || session.needs_refresh(unix_now()),
                session.refresh_token().to_string(),
            )
        };
        if !needs {
            return Ok(self.session.read().access_token().to_string());
        }
        if refresh_token.is_empty() {
            self.session.write().clear_authenticated_session();
            let _ = self.save_session();
            return Err(NcmError::Authentication(
                "music login has expired".to_string(),
            ));
        }
        let response = self.innertube().oauth_refresh(&refresh_token).await?;
        match mapper::parse_token_poll(&response) {
            mapper::TokenPoll::Granted {
                access_token,
                refresh_token,
                expires_in,
            } => {
                self.session.write().set_tokens(
                    access_token.clone(),
                    refresh_token,
                    expires_in,
                    unix_now(),
                );
                self.save_session()?;
                Ok(access_token)
            }
            _ => {
                self.session.write().clear_authenticated_session();
                let _ = self.save_session();
                Err(NcmError::Authentication(
                    "music login has expired".to_string(),
                ))
            }
        }
    }

    async fn web_public(&self, endpoint: &'static str, body: Value) -> Result<Value> {
        self.innertube().web_post(endpoint, body, None).await
    }

    async fn web_optional_auth(&self, endpoint: &'static str, body: Value) -> Result<Value> {
        match self.access_token().await? {
            Some(token) => {
                self.innertube()
                    .web_post(endpoint, body, Some(&token))
                    .await
            }
            None => self.innertube().web_post(endpoint, body, None).await,
        }
    }

    async fn web_auth(&self, endpoint: &'static str, body: Value) -> Result<Value> {
        let token = self
            .access_token()
            .await?
            .ok_or_else(|| NcmError::Authentication("sign in is required".to_string()))?;
        self.innertube()
            .web_post(endpoint, body, Some(&token))
            .await
    }

    pub async fn ensure_anonymous_session(&self) -> Result<()> {
        // Anonymous browsing is always available; Innertube config is scraped
        // lazily per request, so there is no registration step to perform.
        Ok(())
    }

    pub fn invalidate_authenticated_session(&self) -> Result<()> {
        self.session.write().clear_authenticated_session();
        self.save_session()
    }

    pub async fn create_qrcode(&self) -> Result<(PathBuf, String)> {
        let response = self.innertube().oauth_device_code().await?;
        let device = mapper::parse_device_code(&response)
            .ok_or_else(|| NcmError::protocol("device login code missing"))?;
        {
            let mut session = self.session.write();
            session.set_pending(PendingLogin {
                device_code: device.device_code,
                user_code: device.user_code.clone(),
                verification_url: device.verification_url.clone(),
                expires_at: device.expires_at,
                interval: device.interval,
            });
        }
        self.save_session()?;

        let qr_url = mapper::device_login_qr_url(&device.verification_url, &device.user_code);
        let cache_dir = Self::cache_dir();
        std::fs::create_dir_all(&cache_dir)?;
        if let Ok(entries) = std::fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let name = file_name.to_string_lossy();
                if name.starts_with("qrimage_") && name.ends_with(".png") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let path = cache_dir.join(format!("qrimage_{timestamp}.png"));
        let symbol = qrcode_generator::qr::Encoder::new(qrcode_generator::qr::ErrorCorrection::Low)
            .encode_text(&qr_url)
            .map_err(|error| NcmError::protocol_source("encode QR login", error))?;
        qrcode_generator::Renderer::new(&symbol, 200)
            .save_png(&path)
            .map_err(|error| NcmError::protocol_source("render QR login", error))?;
        Ok((path, device.user_code))
    }

    pub async fn login_qr_check(&self, key: String) -> Result<Msg> {
        let mut pending = self.session.read().pending().cloned();
        if pending.as_ref().is_none_or(|item| item.user_code != key)
            && let Ok(Some(disk)) = SessionState::load(&self.session_path)
            && let Some(disk_pending) = disk.pending().cloned()
            && disk_pending.user_code == key
        {
            pending = Some(disk_pending);
        }
        let Some(pending) = pending.filter(|item| item.user_code == key) else {
            return Ok(Msg {
                code: 800,
                msg: "QR code expired".to_string(),
            });
        };
        if pending.expires_at <= unix_now() {
            let mut session = self.session.write();
            if session
                .pending()
                .is_some_and(|item| item.user_code == pending.user_code)
            {
                session.clear_pending();
            }
            drop(session);
            let _ = self.save_session();
            return Ok(Msg {
                code: 800,
                msg: "QR code expired".to_string(),
            });
        }
        let response = self
            .innertube()
            .oauth_device_token(&pending.device_code)
            .await?;
        match mapper::parse_token_poll(&response) {
            mapper::TokenPoll::Granted {
                access_token,
                refresh_token,
                expires_in,
            } => {
                let mut session = self.session.write();
                session.clear_pending();
                session.set_tokens(access_token, refresh_token, expires_in, unix_now());
                drop(session);
                self.save_session()?;
                Ok(Msg {
                    code: 803,
                    msg: "signed in".to_string(),
                })
            }
            mapper::TokenPoll::Pending => Ok(Msg {
                code: 801,
                msg: "waiting for confirmation".to_string(),
            }),
            mapper::TokenPoll::Denied => {
                let mut session = self.session.write();
                session.clear_pending();
                drop(session);
                let _ = self.save_session();
                Ok(Msg {
                    code: 800,
                    msg: "QR code expired".to_string(),
                })
            }
        }
    }

    pub async fn login_status(&self) -> Result<LoginInfo> {
        if !self.session.read().has_login() {
            self.reload_session_from_disk_if_login();
        }
        if !self.session.read().has_login() {
            return Ok(LoginInfo {
                code: 200,
                ..Default::default()
            });
        }
        self.account_info().await
    }

    pub async fn authenticated_login_status(&self) -> Result<LoginInfo> {
        let login = self.login_status().await?;
        if login.code == 200 && login.user_id > 0 {
            Ok(login)
        } else {
            Err(NcmError::Authentication(
                "saved music login is no longer valid".to_string(),
            ))
        }
    }

    pub async fn refresh_login(&self) -> Result<()> {
        if !self.has_authenticated_session() {
            return Err(NcmError::Authentication(
                "login refresh requires an authenticated session".to_string(),
            ));
        }
        let _ = self.ensure_fresh_token().await?;
        Ok(())
    }

    pub async fn account_info(&self) -> Result<LoginInfo> {
        let response = self.web_auth("account/account_menu", json!({})).await?;
        mapper::account_info(&response, &mut self.ids.write())
            .ok_or_else(|| NcmError::protocol("account header missing"))
    }

    pub async fn membership_info(&self, _user_id: u64, base: &VipInfo) -> Result<VipInfo> {
        Ok(base.clone().without_badges())
    }

    pub async fn logout(&self) -> Result<()> {
        self.session.write().clear_authenticated_session();
        self.save_session()?;
        Ok(())
    }

    async fn fetch_playlist_pages(
        &self,
        playlist_id: u64,
        max_pages: usize,
    ) -> Result<(
        Option<PlaylistDetail>,
        Vec<Track>,
        Vec<u64>,
        HashMap<u64, String>,
    )> {
        let raw = self
            .ids
            .read()
            .raw_playlist_for(playlist_id)
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown playlist id"))?;
        let browse_id = format!("VL{raw}");
        let mut value = self
            .web_optional_auth("browse", json!({ "browseId": browse_id }))
            .await?;
        let mut detail: Option<PlaylistDetail> = None;
        let mut tracks: Vec<Track> = Vec::new();
        let mut track_ids: Vec<u64> = Vec::new();
        let mut set_video_ids: HashMap<u64, String> = HashMap::new();
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut pages = 0usize;
        loop {
            let page = {
                let mut ids = self.ids.write();
                let mut cache = self.cache.write();
                mapper::playlist_page(&value, &mut ids, &mut cache)
            };
            if let Some(page_detail) = page.detail
                && detail.is_none()
            {
                detail = Some(page_detail);
            }
            for track in page.tracks {
                if seen.insert(track.id) {
                    track_ids.push(track.id);
                    tracks.push(track);
                }
            }
            set_video_ids.extend(page.set_video_ids);
            pages += 1;
            let Some(token) = page.continuation.filter(|_| pages < max_pages) else {
                break;
            };
            value = self
                .web_optional_auth("browse", json!({ "continuation": token }))
                .await?;
        }
        self.persist_ids();
        Ok((detail, tracks, track_ids, set_video_ids))
    }

    fn finish_playlist_detail(
        &self,
        playlist_id: u64,
        detail: Option<PlaylistDetail>,
        tracks: Vec<Track>,
        track_ids: &[u64],
    ) -> PlaylistDetail {
        let mut detail = detail.unwrap_or_else(|| PlaylistDetail {
            id: playlist_id,
            name: if self
                .ids
                .read()
                .raw_playlist_for(playlist_id)
                .is_some_and(|raw| raw == "LM")
            {
                "Liked Music".to_string()
            } else {
                "Playlist".to_string()
            },
            cover_url: tracks
                .first()
                .map(|track| track.cover_url().to_string())
                .unwrap_or_default(),
            description: String::new(),
            create_time: 0,
            track_update_time: 0,
            creator: UserSummary::default(),
            track_count: 0,
            subscribed: false,
            tracks: Vec::new(),
        });
        detail.id = playlist_id;
        detail.track_count = tracks.len() as u64;
        detail.track_update_time = mapper::track_ids_hash(track_ids);
        if detail.cover_url.is_empty() {
            detail.cover_url = tracks
                .first()
                .map(|track| track.cover_url().to_string())
                .unwrap_or_default();
        }
        detail.tracks = tracks;
        detail
    }

    async fn playlist_detail_or_radar(&self, playlist_id: u64) -> Result<PlaylistDetail> {
        if playlist_id == PRIVATE_RADAR_PLAYLIST_ID {
            let tracks = self.recommend_tracks().await.unwrap_or_default();
            let track_ids: Vec<u64> = tracks.iter().map(|track| track.id).collect();
            let mut detail = self.finish_playlist_detail(
                playlist_id,
                Some(PlaylistDetail {
                    id: playlist_id,
                    name: "Private Radar".to_string(),
                    cover_url: String::new(),
                    description: String::new(),
                    create_time: 0,
                    track_update_time: 0,
                    creator: UserSummary::default(),
                    track_count: 0,
                    subscribed: false,
                    tracks: Vec::new(),
                }),
                tracks,
                &track_ids,
            );
            detail.id = playlist_id;
            return Ok(detail);
        }
        if self.ids.read().raw_playlist_for(playlist_id) == Some(RADAR_KEY) {
            return Err(NcmError::protocol("reserved playlist id"));
        }
        let (detail, tracks, track_ids, _) = self
            .fetch_playlist_pages(playlist_id, PLAYLIST_MAX_PAGES)
            .await?;
        Ok(self.finish_playlist_detail(playlist_id, detail, tracks, &track_ids))
    }

    pub async fn playlist_detail(&self, playlist_id: u64) -> Result<PlaylistDetail> {
        self.playlist_detail_or_radar(playlist_id).await
    }

    pub async fn playlist_detail_preview(
        &self,
        playlist_id: u64,
    ) -> Result<(PlaylistDetail, Vec<u64>)> {
        let detail = self.playlist_detail_or_radar(playlist_id).await?;
        let track_ids: Vec<u64> = detail.tracks.iter().map(|track| track.id).collect();
        Ok((detail, track_ids))
    }

    pub async fn artist_detail(&self, artist_id: u64) -> Result<ArtistDetail> {
        let channel = self
            .ids
            .read()
            .artist_channel_for(artist_id)
            .filter(|channel| channel.starts_with("UC"))
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown artist id"))?;
        let value = self
            .web_public("browse", json!({ "browseId": channel }))
            .await?;
        let mut detail = {
            let mut ids = self.ids.write();
            let mut cache = self.cache.write();
            mapper::artist_detail(&value, &mut ids, &mut cache)
        };
        detail.id = artist_id;
        self.persist_ids();
        Ok(detail)
    }

    pub async fn album_detail(&self, album_id: u64) -> Result<AlbumDetail> {
        let browse_id = self
            .ids
            .read()
            .album_browse_for(album_id)
            .filter(|browse_id| browse_id.starts_with("MPRE"))
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown album id"))?;
        let value = self
            .web_public("browse", json!({ "browseId": browse_id }))
            .await?;
        let detail = {
            let mut ids = self.ids.write();
            let mut cache = self.cache.write();
            mapper::album_page(&value, album_id, &mut ids, &mut cache)
        };
        self.persist_ids();
        Ok(detail)
    }

    pub async fn user_detail(&self, user_id: u64) -> Result<UserDetail> {
        let (nickname, avatar_url) = if self.session.read().has_login() {
            match self.account_info().await {
                Ok(info) => (info.nickname, info.avatar_url),
                Err(_) => ("YouTube Music".to_string(), String::new()),
            }
        } else {
            ("YouTube Music".to_string(), String::new())
        };
        Ok(UserDetail {
            user_id,
            artist_id: 0,
            nickname,
            artist_name: String::new(),
            signature: String::new(),
            follows: 0,
            followeds: 0,
            avatar_url,
            background_url: String::new(),
            vip: VipInfo::default(),
        })
    }

    pub async fn song_quality(&self, song_id: u64) -> Result<SongQualityDetail> {
        Ok(SongQualityDetail {
            song_id,
            options: Vec::new(),
            highest_available: None,
        })
    }

    pub async fn resolve_track_urls(
        &self,
        ids: &[u64],
        requested: NcmQualityLevel,
    ) -> Result<Vec<TrackUrl>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        stream::iter(ids.iter().copied().map(|song_id| {
            let client = self.clone();
            async move { client.resolve_track_url(song_id, requested).await }
        }))
        .buffered(3)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .collect()
    }

    pub async fn resolve_track_url(
        &self,
        song_id: u64,
        requested: NcmQualityLevel,
    ) -> Result<TrackUrl> {
        let video_id = self
            .ids
            .read()
            .video_id_for(song_id)
            .map(str::to_string)
            .ok_or(NcmError::PlaybackUnavailable { song_id })?;
        let token = self.access_token().await.unwrap_or(None);
        let value = self.innertube().player(&video_id, token.as_deref()).await?;
        if let Some(failure) = mapper::playability_failure(&value) {
            return match failure {
                mapper::PlayabilityFailure::Authentication(reason) => {
                    Err(NcmError::Authentication(reason))
                }
                mapper::PlayabilityFailure::Unavailable => {
                    Err(NcmError::PlaybackUnavailable { song_id })
                }
            };
        }
        let format =
            mapper::select_audio_format(&value).ok_or(NcmError::PlaybackUnavailable { song_id })?;
        Ok(TrackUrl {
            is_trial: false,
            id: song_id,
            url: format.url,
            requested_level: requested,
            level: format.level,
            rate: format.rate,
            size: format.size,
            format: Some(format.format),
            sample_rate: format.sample_rate,
            bit_depth: None,
            channels: format.channels,
            channel_layout: None,
            immerse_type: None,
        })
    }

    pub async fn track_detail(&self, ids: &[u64]) -> Result<Vec<Track>> {
        let mut resolved: Vec<(u64, String)> = Vec::with_capacity(ids.len());
        let mut hits: HashMap<u64, Track> = HashMap::new();
        let mut missing: Vec<(u64, String)> = Vec::new();
        {
            let registry = self.ids.read();
            let cache = self.cache.read();
            for id in ids.iter().copied() {
                let Some(video_id) = registry.video_id_for(id).map(str::to_string) else {
                    continue;
                };
                if let Some(track) = cache.get(&video_id) {
                    hits.insert(id, track);
                } else {
                    missing.push((id, video_id.clone()));
                }
                resolved.push((id, video_id));
            }
        }
        if missing.is_empty() {
            return Ok(resolved
                .iter()
                .filter_map(|(id, _)| hits.get(id).cloned())
                .collect());
        }
        let token = self.access_token().await.unwrap_or(None);
        for (id, video_id) in missing {
            match self.innertube().player(&video_id, token.as_deref()).await {
                Ok(value) => {
                    let mut registry = self.ids.write();
                    let mut cache = self.cache.write();
                    match mapper::track_from_player(&value, &mut registry, &mut cache) {
                        Some(track) => {
                            hits.insert(id, track);
                        }
                        None => {
                            tracing::debug!(song_id = id, "ytm_player_metadata_missing");
                        }
                    }
                }
                Err(error) => tracing::debug!(%error, song_id = id, "ytm_player_metadata_failed"),
            }
        }
        self.persist_ids();
        Ok(resolved
            .iter()
            .filter_map(|(id, _)| hits.get(id).cloned())
            .collect())
    }

    pub async fn song_lyric(&self, music_id: u64) -> Result<Lyrics> {
        let Some(video_id) = self.ids.read().video_id_for(music_id).map(str::to_string) else {
            return Ok(Lyrics::default());
        };
        let next = self
            .web_public("next", json!({ "videoId": video_id }))
            .await?;
        let Some(lyrics_browse_id) = mapper::next_lyrics_browse_id(&next) else {
            return Ok(Lyrics::default());
        };
        let page = self
            .web_public("browse", json!({ "browseId": lyrics_browse_id }))
            .await?;
        Ok(mapper::lyrics_from_browse(&page))
    }

    pub async fn scrobble_song(
        &self,
        song_id: u64,
        _source_id: Option<u64>,
        time_secs: u64,
    ) -> Result<ScrobbleResult> {
        if song_id == 0 || time_secs == 0 {
            return Err(NcmError::protocol(
                "scrobble requires a song identity and positive play time",
            ));
        }
        // YouTube Music has no public play-count feedback endpoint; report the
        // local playback as accepted so callers keep the same flow.
        Ok(ScrobbleResult {
            startplay_confirmed: true,
            play_confirmed: true,
        })
    }

    pub async fn recommend_playlists(&self) -> Result<Vec<PlaylistSummary>> {
        let value = self
            .web_optional_auth("browse", json!({ "browseId": "FEmusic_home" }))
            .await?;
        let playlists = mapper::playlist_summaries_from_page(&value, &mut self.ids.write());
        self.persist_ids();
        Ok(playlists)
    }

    async fn radio_tracks_from_seed(&self, seed: &str) -> Result<Vec<Track>> {
        let token = self.access_token().await.unwrap_or(None);
        let value = self
            .innertube()
            .web_post(
                "next",
                json!({
                    "videoId": seed,
                    "playlistId": format!("RDAMVM{seed}"),
                    "enablePersistentPlaylistPanel": true,
                    "isAudioOnly": true,
                    "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
                }),
                token.as_deref(),
            )
            .await?;
        let tracks = {
            let mut ids = self.ids.write();
            let mut cache = self.cache.write();
            mapper::radio_tracks(&value, &mut ids, &mut cache)
        };
        self.persist_ids();
        Ok(tracks)
    }

    async fn first_liked_video_id(&self) -> Option<String> {
        let value = self
            .web_auth("browse", json!({ "browseId": "VLLM" }))
            .await
            .ok()?;
        let tracks = {
            let mut ids = self.ids.write();
            let mut cache = self.cache.write();
            mapper::playlist_page(&value, &mut ids, &mut cache).tracks
        };
        let video_id = tracks
            .first()
            .and_then(|track| self.ids.read().video_id_for(track.id).map(str::to_string));
        self.persist_ids();
        video_id
    }

    async fn mix_tracks_from_home(&self) -> Result<Vec<Track>> {
        let home = self
            .web_public("browse", json!({ "browseId": "FEmusic_home" }))
            .await?;
        let first_playlist = mapper::playlist_summaries_from_page(&home, &mut self.ids.write())
            .into_iter()
            .next();
        if let Some(playlist) = first_playlist {
            let (_, tracks, _, _) = self.fetch_playlist_pages(playlist.id, 1).await?;
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
        self.radio_tracks_from_seed("dQw4w9WgXcQ").await
    }

    pub async fn recommend_tracks(&self) -> Result<Vec<Track>> {
        if self.session.read().has_login()
            && let Some(seed) = self.first_liked_video_id().await
        {
            let tracks = self.radio_tracks_from_seed(&seed).await?;
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
        self.mix_tracks_from_home().await
    }

    async fn playlist_pool(&self, target: usize, curated_only: bool) -> Vec<PlaylistSummary> {
        let mut pool: Vec<PlaylistSummary> = Vec::new();
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut push = |summaries: Vec<PlaylistSummary>, pool: &mut Vec<PlaylistSummary>| {
            for summary in summaries {
                if curated_only && summary.creator.nickname != "YouTube Music" {
                    continue;
                }
                if seen.insert(summary.id) {
                    pool.push(summary);
                }
            }
        };
        if let Ok(charts) = self
            .web_public("browse", json!({ "browseId": "FEmusic_charts" }))
            .await
        {
            let summaries = mapper::playlist_summaries_from_page(&charts, &mut self.ids.write());
            push(summaries, &mut pool);
        }
        if pool.len() < target
            && let Ok(home) = self
                .web_public("browse", json!({ "browseId": "FEmusic_home" }))
                .await
        {
            let summaries = mapper::playlist_summaries_from_page(&home, &mut self.ids.write());
            push(summaries, &mut pool);
        }
        if pool.len() < target
            && let Ok(explore) = self
                .web_public("browse", json!({ "browseId": "FEmusic_moods_and_genres" }))
                .await
        {
            let categories = mapper::explore_category_params(&explore);
            for (_, params) in categories.into_iter().take(POOL_MAX_CATEGORIES) {
                if pool.len() >= target {
                    break;
                }
                if let Ok(category) = self
                    .web_public(
                        "browse",
                        json!({
                            "browseId": "FEmusic_moods_and_genres_category",
                            "params": params,
                        }),
                    )
                    .await
                {
                    let summaries =
                        mapper::playlist_summaries_from_page(&category, &mut self.ids.write());
                    push(summaries, &mut pool);
                }
            }
        }
        self.persist_ids();
        pool
    }

    pub async fn high_quality_playlists(
        &self,
        _cat: &str,
        _before: Option<u64>,
        limit: u16,
    ) -> Result<Vec<PlaylistSummary>> {
        let limit = limit as usize;
        let pool = self.playlist_pool(limit, true).await;
        Ok(pool.into_iter().take(limit).collect())
    }

    pub async fn hot_playlists(
        &self,
        _cat: &str,
        offset: u16,
        limit: u16,
    ) -> Result<Vec<PlaylistSummary>> {
        let offset = offset as usize;
        let limit = limit as usize;
        let pool = self.playlist_pool(offset + limit, false).await;
        Ok(pool.into_iter().skip(offset).take(limit).collect())
    }

    pub async fn like_song(&self, track_id: u64, like: bool) -> Result<LikeResult> {
        if track_id == 0 {
            return Err(NcmError::protocol("like mutation requires a track ID"));
        }
        let video_id = self
            .ids
            .read()
            .video_id_for(track_id)
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown track id"))?;
        let endpoint = if like { "like/like" } else { "like/removelike" };
        let response = self
            .web_auth(endpoint, json!({ "target": { "videoId": video_id } }))
            .await?;
        ensure_no_error(&response, "like mutation")?;
        let liked_playlist_id = self.ids.write().liked_playlist_id();
        if like {
            self.persist_ids();
        }
        Ok(LikeResult {
            liked: like,
            playlist_id: Some(liked_playlist_id),
            protocol: LikeProtocol::LegacyWeapi,
        })
    }

    pub async fn download_img<I>(
        &self,
        url: I,
        path: PathBuf,
        resize: Option<(u16, u16)>,
    ) -> Result<()>
    where
        I: Into<String>,
    {
        if path.exists() {
            return Ok(());
        }
        let bytes = self.image_bytes(url, resize).await?;
        tokio::fs::write(path, bytes).await?;
        Ok(())
    }

    /// Fetch disposable artwork without creating a persistent image file.
    pub async fn image_bytes<I: Into<String>>(
        &self,
        url: I,
        _resize: Option<(u16, u16)>,
    ) -> Result<Vec<u8>> {
        let source_url = url.into();
        let mut builder = reqwest::Client::builder().timeout(IMAGE_REQUEST_TIMEOUT);
        if let Some(proxy) = self.proxy.read().clone() {
            builder = builder.proxy(reqwest::Proxy::all(proxy)?);
        }
        let client = builder.build()?;
        let mut last_http_error = None;
        let mut last_protocol_error = None;
        for attempt in 0..IMAGE_DOWNLOAD_ATTEMPTS {
            let response = match client.get(&source_url).send().await {
                Ok(response) => response,
                Err(error) => {
                    last_http_error = Some(error);
                    continue;
                }
            };
            let status = response.status();
            if !status.is_success() {
                last_http_error = response.error_for_status().err();
                if status.is_server_error() && attempt + 1 < IMAGE_DOWNLOAD_ATTEMPTS {
                    continue;
                }
                break;
            }
            let bytes = match response.bytes().await {
                Ok(bytes) => bytes,
                Err(error) => {
                    last_http_error = Some(error);
                    continue;
                }
            };
            if !has_supported_image_signature(&bytes) {
                last_protocol_error = Some(format!(
                    "image endpoint returned non-image bytes for `{source_url}`"
                ));
                break;
            }
            return Ok(bytes.to_vec());
        }
        if let Some(error) = last_http_error {
            Err(error.into())
        } else {
            Err(NcmError::protocol(last_protocol_error.unwrap_or_else(
                || "image endpoint returned no usable response".to_string(),
            )))
        }
    }

    pub async fn playlist_subscribe(&self, subscribe: bool, playlist_id: u64) -> Result<()> {
        let raw = self
            .ids
            .read()
            .raw_playlist_for(playlist_id)
            .filter(|raw| *raw != RADAR_KEY)
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown playlist id"))?;
        let endpoint = if subscribe {
            "like/like"
        } else {
            "like/removelike"
        };
        let response = self
            .web_auth(endpoint, json!({ "target": { "playlistId": raw } }))
            .await?;
        ensure_no_error(&response, "playlist subscription")
    }

    pub async fn personal_fm_tracks(&self) -> Result<Vec<Track>> {
        self.recommend_tracks().await
    }

    fn search_body(keyword: &str, search_type: SearchType) -> Value {
        let mut body = json!({ "query": keyword });
        if let Some(params) = search_params(search_type) {
            body["params"] = json!(params);
        }
        body
    }

    pub async fn search(
        &self,
        keywords: &str,
        search_type: SearchType,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResponse> {
        let mut response = SearchResponse::default();
        if search_type == SearchType::Radios || limit == 0 {
            if search_type == SearchType::Radios {
                response.radio_count = 0;
            }
            return Ok(response);
        }
        let needed = offset as usize + limit as usize;
        let mut value = self
            .web_public("search", Self::search_body(keywords, search_type))
            .await?;
        let mut tracks = Vec::new();
        let mut albums = Vec::new();
        let mut artists = Vec::new();
        let mut playlists = Vec::new();
        let mut videos = Vec::new();
        let mut pages = 0usize;
        let continuation;
        loop {
            let page = {
                let mut ids = self.ids.write();
                let mut cache = self.cache.write();
                mapper::search_page(&value, search_type, &mut ids, &mut cache)
            };
            let page_continuation = page.continuation;
            let before =
                tracks.len() + albums.len() + artists.len() + playlists.len() + videos.len();
            tracks.extend(page.tracks);
            albums.extend(page.albums);
            artists.extend(page.artists);
            playlists.extend(page.playlists);
            videos.extend(page.videos);
            let after =
                tracks.len() + albums.len() + artists.len() + playlists.len() + videos.len();
            pages += 1;
            if after >= needed || page_continuation.is_none() || pages >= SEARCH_MAX_PAGES {
                continuation = page_continuation;
                break;
            }
            // Guard against continuation loops that return no new rows.
            if after == before && pages > 2 {
                continuation = page_continuation;
                break;
            }
            let token = page_continuation.unwrap_or_default();
            value = self
                .web_public("search", json!({ "continuation": token }))
                .await?;
        }
        self.persist_ids();
        let offset = offset as usize;
        let limit = limit as usize;
        fn slice<T>(items: Vec<T>, offset: usize, limit: usize) -> (Vec<T>, bool) {
            let total = items.len();
            let selected: Vec<T> = items.into_iter().skip(offset).take(limit).collect();
            let had_more_items = total > offset + selected.len();
            (selected, had_more_items)
        }
        let (tracks, more_tracks) = slice(tracks, offset, limit);
        let (albums, more_albums) = slice(albums, offset, limit);
        let (artists, more_artists) = slice(artists, offset, limit);
        let (playlists, more_playlists) = slice(playlists, offset, limit);
        let (videos, more_videos) = slice(videos, offset, limit);
        let has_more = |local_more: bool| local_more || continuation.is_some();
        let count = |items: usize, local_more: bool| -> u32 {
            let more = has_more(local_more);
            offset as u32 + items as u32 + u32::from(more)
        };
        response.track_count = count(tracks.len(), more_tracks);
        response.album_count = count(albums.len(), more_albums);
        response.artist_count = count(artists.len(), more_artists);
        response.playlist_count = count(playlists.len(), more_playlists);
        response.video_count = count(videos.len(), more_videos);
        response.tracks = tracks;
        response.albums = albums;
        response.artists = artists;
        response.playlists = playlists;
        response.videos = videos;
        Ok(response)
    }

    pub async fn search_suggestions(&self, keyword: &str) -> Result<Vec<SearchSuggestion>> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Ok(Vec::new());
        }
        let value = self
            .web_public("music/get_search_suggestions", json!({ "input": keyword }))
            .await?;
        Ok(mapper::search_suggestions(&value))
    }

    pub async fn radio_detail(&self, _id: u64) -> Result<RadioDetail> {
        Err(NcmError::business("radio stations are not available"))
    }

    pub async fn radio_programs(
        &self,
        _id: u64,
        _offset: u32,
        _limit: u32,
    ) -> Result<RadioPrograms> {
        Err(NcmError::business("radio stations are not available"))
    }

    pub async fn artist_albums(&self, artist_id: u64, limit: u32) -> Result<Vec<AlbumSummary>> {
        let channel = self
            .ids
            .read()
            .artist_channel_for(artist_id)
            .filter(|channel| channel.starts_with("UC"))
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("unknown artist id"))?;
        let value = self
            .web_public("browse", json!({ "browseId": channel }))
            .await?;
        let albums = mapper::artist_albums(&value, &mut self.ids.write(), limit);
        self.persist_ids();
        Ok(albums)
    }

    pub async fn mutate_playlist_tracks(
        &self,
        playlist_id: u64,
        track_ids: &[u64],
        operation: PlaylistTrackOperation,
    ) -> Result<PlaylistTrackMutation> {
        if playlist_id == 0 {
            return Err(NcmError::protocol(
                "playlist mutation requires a playlist ID",
            ));
        }
        let requested_track_ids: Vec<u64> = {
            let mut normalized = Vec::with_capacity(track_ids.len());
            for track_id in track_ids.iter().copied().filter(|id| *id > 0) {
                if !normalized.contains(&track_id) {
                    normalized.push(track_id);
                }
            }
            normalized
        };
        if requested_track_ids.is_empty() {
            return Err(NcmError::protocol(
                "playlist mutation requires at least one track ID",
            ));
        }
        let raw = self
            .ids
            .read()
            .raw_playlist_for(playlist_id)
            .filter(|raw| *raw != RADAR_KEY && *raw != "LM")
            .map(str::to_string)
            .ok_or_else(|| NcmError::protocol("playlist cannot be edited"))?;
        let mut actions = Vec::new();
        match operation {
            PlaylistTrackOperation::Add => {
                for track_id in &requested_track_ids {
                    let video_id = self
                        .ids
                        .read()
                        .video_id_for(*track_id)
                        .map(str::to_string)
                        .ok_or_else(|| NcmError::protocol("unknown track id"))?;
                    actions.push(json!({
                        "action": "ACTION_ADD_VIDEO",
                        "addedVideoId": video_id,
                    }));
                }
            }
            PlaylistTrackOperation::Delete => {
                let (_, _, _, set_video_ids) = self
                    .fetch_playlist_pages(playlist_id, PLAYLIST_MAX_PAGES)
                    .await?;
                for track_id in &requested_track_ids {
                    let video_id = self
                        .ids
                        .read()
                        .video_id_for(*track_id)
                        .map(str::to_string)
                        .ok_or_else(|| NcmError::protocol("unknown track id"))?;
                    let set_video_id = set_video_ids.get(track_id).cloned().ok_or_else(|| {
                        NcmError::business("playlist item has no removable set id")
                    })?;
                    actions.push(json!({
                        "action": "ACTION_REMOVE_VIDEO",
                        "setVideoId": set_video_id,
                        "removedVideoId": video_id,
                    }));
                }
            }
        }
        let response = self
            .web_auth(
                "browse/edit_playlist",
                json!({
                    "playlistId": raw,
                    "actions": actions,
                }),
            )
            .await?;
        let status = response.get("status").and_then(Value::as_str);
        if let Some(status) = status {
            if !status.contains("SUCCEEDED") {
                return Err(NcmError::business(format!(
                    "playlist edit did not succeed: {status}"
                )));
            }
        } else {
            ensure_no_error(&response, "playlist edit")?;
        }
        Ok(PlaylistTrackMutation {
            operation,
            playlist_id,
            requested_track_ids: requested_track_ids.clone(),
            returned_track_ids: requested_track_ids.clone(),
            changed_count: requested_track_ids.len() as u64,
            cloud_count: None,
            retried_after_code_512: false,
        })
    }

    async fn liked_song_ids(&self) -> Result<Vec<u64>> {
        if !self.session.read().has_login() {
            return Ok(Vec::new());
        }
        let mut value = self
            .web_auth("browse", json!({ "browseId": "VLLM" }))
            .await?;
        let mut ids = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut pages = 0usize;
        loop {
            let (page_ids, continuation) = {
                let mut registry = self.ids.write();
                let mut cache = self.cache.write();
                let page = mapper::playlist_page(&value, &mut registry, &mut cache);
                (page.track_ids, page.continuation)
            };
            for id in page_ids {
                if seen.insert(id) {
                    ids.push(id);
                }
            }
            pages += 1;
            let Some(token) = continuation.filter(|_| pages < PLAYLIST_MAX_PAGES) else {
                break;
            };
            value = self
                .web_auth("browse", json!({ "continuation": token }))
                .await?;
        }
        self.persist_ids();
        Ok(ids)
    }

    pub async fn user_song_id_list(&self, _user_id: u64) -> Result<Vec<u64>> {
        self.liked_song_ids().await
    }

    pub async fn user_playlists(
        &self,
        _user_id: u64,
        offset: u16,
        limit: u16,
    ) -> Result<Vec<PlaylistSummary>> {
        if !self.session.read().has_login() {
            return Ok(Vec::new());
        }
        let value = self
            .web_auth("browse", json!({ "browseId": "FEmusic_liked_playlists" }))
            .await?;
        let playlists = mapper::library_playlists(&value, &mut self.ids.write());
        self.persist_ids();
        Ok(playlists
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect())
    }
}

fn ensure_no_error(response: &Value, operation: &str) -> Result<()> {
    if let Some(error) = response.get("error") {
        let message = match error {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        if !message.is_empty() {
            return Err(NcmError::business(format!("{operation} failed: {message}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_payload_signature_rejects_successful_html_error_pages() {
        assert!(has_supported_image_signature(&[
            0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0
        ]));
        assert!(has_supported_image_signature(b"RIFFxxxxWEBPpayload"));
        assert!(!has_supported_image_signature(b"<html>not an image</html>"));
        assert!(!has_supported_image_signature(&[]));
    }

    #[test]
    fn search_params_are_decoded_inner_tube_values() {
        for kind in [
            SearchType::Songs,
            SearchType::Albums,
            SearchType::Artists,
            SearchType::Playlists,
            SearchType::Videos,
        ] {
            let params = search_params(kind).unwrap();
            assert!(!params.contains('%'), "params must be decoded: {params}");
        }
        assert!(search_params(SearchType::Radios).is_none());
    }

    fn test_paths(name: &str) -> (PathBuf, PathBuf) {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "rustle-ncm-client-test-{}-{counter}-{name}",
            std::process::id()
        ));
        (base.join("cookies.json"), base.join("ytm_ids.json"))
    }

    #[test]
    fn session_file_without_oauth_tokens_is_not_authenticated() {
        let (session_path, ids_path) = test_paths("anon");
        std::fs::create_dir_all(session_path.parent().unwrap()).unwrap();
        std::fs::write(&session_path, br#"{"cookie":"MUSIC_U=legacy"}"#).unwrap();
        let client = NcmClient::from_session_path_with_proxy(session_path, None, ids_path)
            .unwrap()
            .unwrap();
        assert!(!client.has_authenticated_session());
        let saved: Value =
            serde_json::from_slice(&std::fs::read(client.session_path.as_ref()).unwrap()).unwrap();
        assert_eq!(saved["version"], 3);
    }

    #[test]
    fn set_proxy_rejects_invalid_url_and_clear_resets() {
        let mut client = NcmClient::new();
        assert!(client.set_proxy("not a proxy".to_string()).is_err());
        assert!(client.proxy.read().is_none());
        client
            .set_proxy("http://127.0.0.1:7890".to_string())
            .unwrap();
        assert_eq!(
            client.proxy.read().as_deref(),
            Some("http://127.0.0.1:7890")
        );
        client.clear_proxy();
        assert!(client.proxy.read().is_none());
    }

    #[test]
    fn quality_level_mapping_round_trips_canonical_values() {
        let client = NcmClient::new();
        for quality in 0..=8 {
            client.set_quality(quality);
            assert_eq!(
                Some(client.current_quality_level()),
                NcmQualityLevel::from_api_rate(quality)
            );
            assert_eq!(client.quality(), quality);
        }
    }
}
