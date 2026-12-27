//! Pure YouTube Music response parsers, numeric ID registry and track cache.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::models::*;
use super::session::atomic_write;
use super::ytm::unix_now;
use super::{NcmResult, PRIVATE_RADAR_PLAYLIST_ID};

const TRACK_CACHE_LIMIT: usize = 4096;

// ---------------------------------------------------------------------------
// ID registry
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
struct IdMapFile {
    #[serde(default)]
    fwd: HashMap<String, u64>,
}

pub struct IdRegistry {
    fwd: HashMap<String, u64>,
    rev: HashMap<u64, String>,
    path: Option<PathBuf>,
    dirty: bool,
}

impl IdRegistry {
    pub fn in_memory() -> Self {
        let mut registry = Self {
            fwd: HashMap::new(),
            rev: HashMap::new(),
            path: None,
            dirty: false,
        };
        registry
            .fwd
            .insert("p:__private_radar__".to_string(), PRIVATE_RADAR_PLAYLIST_ID);
        registry
            .rev
            .insert(PRIVATE_RADAR_PLAYLIST_ID, "p:__private_radar__".to_string());
        registry
    }

    pub fn load(path: &Path) -> Self {
        let mut registry = Self::in_memory();
        registry.path = Some(path.to_path_buf());
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(file) = serde_json::from_slice::<IdMapFile>(&bytes)
        {
            for (key, id) in file.fwd {
                if id == 0 || id == PRIVATE_RADAR_PLAYLIST_ID {
                    continue;
                }
                if registry.rev.contains_key(&id) {
                    continue;
                }
                registry.rev.insert(id, key.clone());
                registry.fwd.insert(key, id);
            }
        }
        registry
    }

    pub fn register(&mut self, key: &str) -> u64 {
        if let Some(id) = self.fwd.get(key) {
            return *id;
        }
        let mut salt = 0u32;
        let id = loop {
            let candidate = if salt == 0 {
                fnv1a64(key) & 0x7FFF_FFFF_FFFF_FFFF
            } else {
                fnv1a64(&format!("{key}#{salt}")) & 0x7FFF_FFFF_FFFF_FFFF
            };
            let candidate = if candidate == 0 { 1 } else { candidate };
            if !self.rev.contains_key(&candidate) {
                break candidate;
            }
            salt = salt.wrapping_add(1);
        };
        self.fwd.insert(key.to_string(), id);
        self.rev.insert(id, key.to_string());
        self.dirty = true;
        id
    }

    pub fn key_for(&self, id: u64) -> Option<&str> {
        self.rev.get(&id).map(String::as_str)
    }

    pub fn persist(&mut self) -> NcmResult<()> {
        if !self.dirty {
            return Ok(());
        }
        let Some(path) = self.path.clone() else {
            self.dirty = false;
            return Ok(());
        };
        let file = IdMapFile {
            fwd: self.fwd.clone(),
        };
        let bytes = serde_json::to_vec(&file)?;
        atomic_write(&path, &bytes)?;
        self.dirty = false;
        Ok(())
    }

    pub fn track_id(&mut self, video_id: &str) -> u64 {
        self.register(&format!("t:{video_id}"))
    }

    pub fn video_id_for(&self, id: u64) -> Option<&str> {
        self.key_for(id)?.strip_prefix("t:")
    }

    pub fn playlist_id(&mut self, raw_playlist_id: &str) -> u64 {
        let raw = raw_playlist_id
            .strip_prefix("VL")
            .unwrap_or(raw_playlist_id);
        self.register(&format!("p:{raw}"))
    }

    pub fn raw_playlist_for(&self, id: u64) -> Option<&str> {
        self.key_for(id)?.strip_prefix("p:")
    }

    pub fn liked_playlist_id(&mut self) -> u64 {
        self.playlist_id("LM")
    }

    pub fn album_id(&mut self, browse_id: &str) -> u64 {
        self.register(&format!("al:{browse_id}"))
    }

    pub fn album_browse_for(&self, id: u64) -> Option<&str> {
        self.key_for(id)?.strip_prefix("al:")
    }

    pub fn artist_id(&mut self, channel_id: &str) -> u64 {
        self.register(&format!("ar:{channel_id}"))
    }

    pub fn artist_channel_for(&self, id: u64) -> Option<&str> {
        self.key_for(id)?.strip_prefix("ar:")
    }

    pub fn user_id(&mut self, channel_id: &str) -> u64 {
        self.register(&format!("u:{channel_id}"))
    }
}

pub fn fnv1a64(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub struct TrackCache {
    order: VecDeque<String>,
    map: HashMap<String, Track>,
}

impl TrackCache {
    pub fn new() -> Self {
        Self {
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }

    pub fn put(&mut self, video_id: &str, track: Track) {
        if self.map.insert(video_id.to_string(), track).is_none() {
            self.order.push_back(video_id.to_string());
            while self.order.len() > TRACK_CACHE_LIMIT {
                if let Some(oldest) = self.order.pop_front() {
                    self.map.remove(&oldest);
                }
            }
        }
    }

    pub fn get(&self, video_id: &str) -> Option<Track> {
        self.map.get(video_id).cloned()
    }
}

impl Default for TrackCache {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Shared JSON helpers
// ---------------------------------------------------------------------------

pub fn rt(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    match value {
        Value::String(text) => text.clone(),
        Value::Object(map) => {
            if let Some(runs) = map.get("runs").and_then(Value::as_array) {
                return runs
                    .iter()
                    .filter_map(|run| run.get("text").and_then(Value::as_str))
                    .collect();
            }
            if let Some(text) = map.get("simpleText").and_then(Value::as_str) {
                return text.to_string();
            }
            if let Some(content) = map.get("content").and_then(Value::as_str) {
                return content.to_string();
            }
            String::new()
        }
        _ => String::new(),
    }
}

fn walk<'a>(value: &'a Value, visit: &mut impl FnMut(&'a Value)) {
    match value {
        Value::Object(map) => {
            visit(value);
            for child in map.values() {
                walk(child, visit);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk(child, visit);
            }
        }
        _ => {}
    }
}

fn last_thumbnail(thumbnails: Option<&Value>) -> String {
    thumbnails
        .and_then(Value::as_array)
        .and_then(|items| items.last())
        .and_then(|item| item.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn thumbnails_list(value: Option<&Value>) -> String {
    last_thumbnail(value)
}

fn row_thumb(row: &Value) -> String {
    let music = row.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails");
    if music.is_some() {
        return thumbnails_list(music);
    }
    let plain = row.pointer("/thumbnail/thumbnails");
    if plain.is_some() {
        return thumbnails_list(plain);
    }
    String::new()
}

fn two_row_thumb(item: &Value) -> String {
    thumbnails_list(
        item.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
            .or_else(|| item.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails"))
            .or_else(|| item.pointer("/thumbnail/thumbnails")),
    )
}

fn row_flex(row: &Value, index: usize) -> Option<&Value> {
    row.get("flexColumns")?
        .as_array()?
        .get(index)?
        .get("musicResponsiveListItemFlexColumnRenderer")?
        .get("text")
}

fn parse_clock(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() || !text.contains(':') {
        return None;
    }
    let mut total_secs = 0u64;
    let mut parts = 0u32;
    for part in text.split(':') {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let value: u64 = part.parse().ok()?;
        total_secs = total_secs.checked_mul(60)?.checked_add(value)?;
        parts += 1;
    }
    (2..=3).contains(&parts).then_some(total_secs * 1000)
}

fn row_duration_ms(row: &Value) -> u64 {
    for pointer in [
        "/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text",
        "/fixedColumns/0/musicResponsiveListItemFlexColumnRenderer/text",
    ] {
        if let Some(ms) = parse_clock(&rt(row.pointer(pointer))) {
            return ms;
        }
    }
    if let Some(runs) = row_flex(row, 1).and_then(|text| text.get("runs"))
        && let Some(runs) = runs.as_array()
    {
        for run in runs.iter().rev() {
            if let Some(ms) = parse_clock(run.get("text").and_then(Value::as_str).unwrap_or("")) {
                return ms;
            }
        }
    }
    0
}

fn row_video_id(row: &Value) -> Option<String> {
    if let Some(video_id) = row
        .pointer("/playlistItemData/videoId")
        .and_then(Value::as_str)
        && !video_id.is_empty()
    {
        return Some(video_id.to_string());
    }
    for pointer in [
        "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs",
        "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
        "/navigationEndpoint/watchEndpoint/videoId",
    ] {
        if let Some(value) = row.pointer(pointer) {
            if let Some(video_id) = value.as_str()
                && !video_id.is_empty()
            {
                return Some(video_id.to_string());
            }
            if let Some(runs) = value.as_array() {
                for run in runs {
                    if let Some(video_id) = run
                        .pointer("/navigationEndpoint/watchEndpoint/videoId")
                        .and_then(Value::as_str)
                        && !video_id.is_empty()
                    {
                        return Some(video_id.to_string());
                    }
                }
            }
        }
    }
    None
}

fn runs_artists(text: Option<&Value>, registry: &mut IdRegistry) -> Vec<ArtistSummary> {
    let Some(runs) = text
        .and_then(|value| value.get("runs"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut artists = Vec::new();
    for run in runs {
        let browse_id = run
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(Value::as_str);
        let Some(browse_id) = browse_id.filter(|id| id.starts_with("UC")) else {
            continue;
        };
        let name = run.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if name.is_empty()
            || artists
                .iter()
                .any(|artist: &ArtistSummary| artist.name == name)
        {
            continue;
        }
        artists.push(ArtistSummary {
            id: registry.artist_id(browse_id),
            name: name.to_string(),
            image_url: String::new(),
        });
    }
    artists
}

fn runs_album(text: Option<&Value>, registry: &mut IdRegistry) -> Option<(u64, String)> {
    let runs = text?.get("runs")?.as_array()?;
    for run in runs {
        let Some(browse_id) = run
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(Value::as_str)
        else {
            continue;
        };
        if browse_id.starts_with("MPRE") {
            return Some((
                registry.album_id(browse_id),
                run.get("text").and_then(Value::as_str)?.trim().to_string(),
            ));
        }
    }
    None
}

fn fallback_artists_by_name(text: Option<&Value>, registry: &mut IdRegistry) -> Vec<ArtistSummary> {
    let joined = rt(text);
    let first = joined.split('•').next().unwrap_or("").trim();
    if first.is_empty() {
        return Vec::new();
    }
    vec![ArtistSummary {
        id: registry.artist_id(&format!("name:{first}")),
        name: first.to_string(),
        image_url: String::new(),
    }]
}

fn push_track_cache(cache: &mut TrackCache, video_id: &str, track: &Track) {
    cache.put(video_id, track.clone());
}

struct TrackFallback<'a> {
    artists: &'a [ArtistSummary],
    album: Option<(u64, &'a str, &'a str)>,
    track_number: Option<u32>,
    year: Option<u32>,
}

fn parse_responsive_track(
    row: &Value,
    fallback: TrackFallback<'_>,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> Option<Track> {
    let video_id = row_video_id(row)?;
    let title = rt(row_flex(row, 0));
    if title.trim().is_empty() {
        return None;
    }
    let mut artists = runs_artists(row_flex(row, 1), registry);
    if artists.is_empty() && !fallback.artists.is_empty() {
        artists = fallback.artists.to_vec();
    }
    if artists.is_empty() {
        artists = fallback_artists_by_name(row_flex(row, 1), registry);
    }
    let thumb = row_thumb(row);
    let album = if let Some((id, name, image)) = fallback.album {
        AlbumSummary {
            id,
            name: name.to_string(),
            image_url: if image.is_empty() {
                thumb
            } else {
                image.to_string()
            },
            artists: Vec::new(),
            publish_time: 0,
            tags: String::new(),
        }
    } else if let Some((id, name)) = runs_album(row_flex(row, 1), registry) {
        AlbumSummary {
            id,
            name,
            image_url: thumb,
            artists: Vec::new(),
            publish_time: 0,
            tags: String::new(),
        }
    } else {
        AlbumSummary {
            image_url: thumb,
            ..Default::default()
        }
    };
    let track = Track {
        id: registry.track_id(&video_id),
        title,
        artists,
        album,
        duration_ms: row_duration_ms(row),
        availability: TrackAvailability::Free,
        track_number: fallback.track_number,
        year: fallback.year,
        genre: None,
        quality_options: Vec::new(),
    };
    push_track_cache(cache, &video_id, &track);
    Some(track)
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct SearchPage {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub playlists: Vec<PlaylistSummary>,
    pub videos: Vec<VideoSummary>,
    pub continuation: Option<String>,
}

fn shelf_from_response(value: &Value) -> Option<&Value> {
    if let Some(shelf) = value.pointer("/continuationContents/musicShelfContinuation") {
        return Some(shelf);
    }
    let sections = value
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array)?;
    sections
        .iter()
        .find_map(|section| section.get("musicShelfRenderer"))
}

fn shelf_continuation(shelf: &Value) -> Option<String> {
    if let Some(token) = shelf
        .pointer("/continuations/0/nextContinuationData/continuation")
        .and_then(Value::as_str)
    {
        return Some(token.to_string());
    }
    if let Some(token) = shelf
        .pointer("/continuations/0/reloadContinuationData/continuation")
        .and_then(Value::as_str)
    {
        return Some(token.to_string());
    }
    let contents = shelf.get("contents")?.as_array()?;
    for item in contents.iter().rev() {
        if let Some(token) = item
            .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
            .and_then(Value::as_str)
        {
            return Some(token.to_string());
        }
    }
    None
}

fn parse_search_album(row: &Value, registry: &mut IdRegistry) -> Option<AlbumSummary> {
    let browse_id = row
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)?;
    if !browse_id.starts_with("MPRE") {
        return None;
    }
    let title = rt(row_flex(row, 0));
    if title.is_empty() {
        return None;
    }
    let artists = runs_artists(row_flex(row, 1), registry);
    let subtitle = rt(row_flex(row, 1));
    let mut parts = subtitle.split('•').map(str::trim);
    let kind = parts.next().unwrap_or("").to_string();
    let mut publish_time = 0u64;
    for part in subtitle.split('•') {
        let part = part.trim();
        if part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_digit()) {
            publish_time = part.parse().unwrap_or(0);
        }
    }
    Some(AlbumSummary {
        id: registry.album_id(browse_id),
        name: title,
        image_url: row_thumb(row),
        artists,
        publish_time,
        tags: kind,
    })
}

fn parse_search_playlist(row: &Value, registry: &mut IdRegistry) -> Option<PlaylistSummary> {
    let browse_id = row
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)?;
    if !browse_id.starts_with("VL") {
        return None;
    }
    let title = rt(row_flex(row, 0));
    if title.is_empty() {
        return None;
    }
    let creator = playlist_creator(row_flex(row, 1), registry);
    Some(PlaylistSummary {
        id: registry.playlist_id(browse_id),
        name: title,
        cover_url: row_thumb(row),
        creator,
        subscribed: false,
        is_liked_songs: false,
    })
}

pub fn search_page(
    value: &Value,
    search_type: SearchType,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> SearchPage {
    let mut page = SearchPage::default();
    let Some(shelf) = shelf_from_response(value) else {
        return page;
    };
    page.continuation = shelf_continuation(shelf);
    let Some(rows) = shelf.get("contents").and_then(Value::as_array) else {
        return page;
    };
    for entry in rows {
        let Some(row) = entry.get("musicResponsiveListItemRenderer") else {
            continue;
        };
        match search_type {
            SearchType::Songs => {
                let fallback = TrackFallback {
                    artists: &[],
                    album: None,
                    track_number: None,
                    year: None,
                };
                if let Some(track) = parse_responsive_track(row, fallback, registry, cache) {
                    page.tracks.push(track);
                }
            }
            SearchType::Videos => {
                let video_id = row_video_id(row);
                let title = rt(row_flex(row, 0));
                if let (Some(video_id), false) = (video_id, title.is_empty()) {
                    let artists = runs_artists(row_flex(row, 1), registry);
                    let artist_name = artists
                        .first()
                        .map(|artist| artist.name.clone())
                        .unwrap_or_default();
                    page.videos.push(VideoSummary {
                        id: registry.track_id(&video_id),
                        name: title,
                        cover_url: row_thumb(row),
                        artist_name,
                        duration_ms: row_duration_ms(row),
                        play_count: 0,
                    });
                }
            }
            SearchType::Albums => {
                if let Some(album) = parse_search_album(row, registry) {
                    page.albums.push(album);
                }
            }
            SearchType::Artists => {
                let browse_id = row
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(Value::as_str);
                let name = rt(row_flex(row, 0));
                if let Some(browse_id) = browse_id.filter(|id| id.starts_with("UC"))
                    && !name.is_empty()
                {
                    page.artists.push(ArtistSummary {
                        id: registry.artist_id(browse_id),
                        name,
                        image_url: row_thumb(row),
                    });
                }
            }
            SearchType::Playlists => {
                if let Some(playlist) = parse_search_playlist(row, registry) {
                    page.playlists.push(playlist);
                }
            }
            SearchType::Radios => {}
        }
    }
    page
}

fn playlist_creator(text: Option<&Value>, registry: &mut IdRegistry) -> UserSummary {
    let artists = runs_artists(text, registry);
    if let Some(artist) = artists.first() {
        return UserSummary {
            id: artist.id,
            nickname: artist.name.clone(),
            avatar_url: String::new(),
            vip: VipInfo::default(),
        };
    }
    let joined = rt(text);
    let last = joined
        .split('•')
        .map(str::trim)
        .rfind(|part| !part.is_empty())
        .unwrap_or("YouTube Music");
    let nickname = if last.chars().all(|ch| {
        ch.is_ascii_digit() || ch == '.' || ch == ',' || ch == 'K' || ch == 'M' || ch == 'B'
    }) && joined.contains('•')
    {
        joined
            .split('•')
            .map(str::trim)
            .find(|part| !part.is_empty())
            .unwrap_or(last)
            .to_string()
    } else {
        last.to_string()
    };
    UserSummary {
        id: 0,
        nickname,
        avatar_url: String::new(),
        vip: VipInfo::default(),
    }
}

// ---------------------------------------------------------------------------
// Two-row items (carousels / grids) and playlist summaries
// ---------------------------------------------------------------------------

fn two_row_title(item: &Value) -> String {
    rt(item.get("title"))
}

fn two_row_browse_id(item: &Value) -> Option<String> {
    if let Some(browse_id) = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
    {
        return Some(browse_id.to_string());
    }
    let runs = item.pointer("/title/runs")?.as_array()?;
    runs.iter().find_map(|run| {
        run.pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

fn two_row_subtitle(item: &Value) -> String {
    rt(item.get("subtitle"))
}

fn playlist_summary_from_two_row(
    item: &Value,
    registry: &mut IdRegistry,
) -> Option<PlaylistSummary> {
    let browse_id = two_row_browse_id(item)?;
    if !browse_id.starts_with("VL") {
        return None;
    }
    let name = two_row_title(item);
    if name.is_empty() {
        return None;
    }
    let creator = playlist_creator(item.get("subtitle"), registry);
    Some(PlaylistSummary {
        id: registry.playlist_id(&browse_id),
        name,
        cover_url: two_row_thumb(item),
        creator,
        subscribed: false,
        is_liked_songs: false,
    })
}

fn album_summary_from_two_row(item: &Value, registry: &mut IdRegistry) -> Option<AlbumSummary> {
    let browse_id = two_row_browse_id(item)?;
    if !browse_id.starts_with("MPRE") {
        return None;
    }
    let name = two_row_title(item);
    if name.is_empty() {
        return None;
    }
    let subtitle = two_row_subtitle(item);
    let mut publish_time = 0u64;
    let mut tags = String::new();
    for part in subtitle.split('•').map(str::trim) {
        if part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_digit()) {
            publish_time = part.parse().unwrap_or(0);
        } else if tags.is_empty()
            && matches!(part, "Album" | "Single" | "EP" | "Live" | "Compilation")
        {
            tags = part.to_string();
        }
    }
    let artists = runs_artists(item.get("subtitle"), registry);
    Some(AlbumSummary {
        id: registry.album_id(&browse_id),
        name,
        image_url: two_row_thumb(item),
        artists,
        publish_time,
        tags,
    })
}

fn collect_two_rows<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    walk(value, &mut |node| {
        if let Some(map) = node.as_object()
            && let Some(item) = map.get("musicTwoRowItemRenderer")
        {
            out.push(item);
        }
    });
}

/// Extract playlist summaries from any browse page (home, explore, charts,
/// new releases). Order follows document order; duplicates are removed.
pub fn playlist_summaries_from_page(
    value: &Value,
    registry: &mut IdRegistry,
) -> Vec<PlaylistSummary> {
    let mut items = Vec::new();
    collect_two_rows(value, &mut items);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if let Some(summary) = playlist_summary_from_two_row(item, registry)
            && seen.insert(summary.id)
        {
            out.push(summary);
        }
    }
    out
}

/// Moods/genres buttons from `FEmusic_moods_and_genres`.
pub fn explore_category_params(value: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk(value, &mut |node| {
        if let Some(button) = node.get("musicNavigationButtonRenderer") {
            let label = rt(button.get("buttonText"));
            if let Some(params) = button
                .pointer("/clickCommand/browseEndpoint/params")
                .and_then(Value::as_str)
                && !label.is_empty()
            {
                out.push((label, params.to_string()));
            }
        }
    });
    out
}

/// Library playlists grid: first item is the "New playlist" creation tile.
pub fn library_playlists(value: &Value, registry: &mut IdRegistry) -> Vec<PlaylistSummary> {
    let mut grid_items: Option<&Vec<Value>> = None;
    walk(value, &mut |node| {
        if grid_items.is_none()
            && let Some(items) = node.get("gridRenderer").and_then(|grid| grid.get("items"))
            && let Some(items) = items.as_array()
        {
            grid_items = Some(items);
        }
    });
    let Some(items) = grid_items else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in items.iter().skip(1) {
        if let Some(item) = entry.get("musicTwoRowItemRenderer")
            && let Some(summary) = playlist_summary_from_two_row(item, registry)
        {
            out.push(summary);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Playlist
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct PlaylistPage {
    pub detail: Option<PlaylistDetail>,
    pub tracks: Vec<Track>,
    pub track_ids: Vec<u64>,
    pub set_video_ids: HashMap<u64, String>,
    pub continuation: Option<String>,
}

pub fn track_ids_hash(track_ids: &[u64]) -> u64 {
    let joined = track_ids
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    fnv1a64(&joined)
}

fn parse_count_before(text: &str, needles: &[&str]) -> Option<u64> {
    for part in text.split('•') {
        let part = part.trim();
        for needle in needles {
            if let Some(prefix) = part.strip_suffix(needle) {
                let number = prefix.trim().replace(',', "");
                if let Ok(value) = number.parse::<u64>() {
                    return Some(value);
                }
            }
        }
    }
    None
}

fn parse_year_after_dot(text: &str) -> u64 {
    for part in text.split('•').map(str::trim) {
        if part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_digit()) {
            return part.parse().unwrap_or(0);
        }
    }
    0
}

pub fn playlist_page(
    value: &Value,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> PlaylistPage {
    let mut page = PlaylistPage::default();

    // Header (first page only).
    let header_content = value
        .pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0");
    if let Some(header_entry) = header_content {
        let (header, _owned) =
            if let Some(editable) = header_entry.get("musicEditablePlaylistDetailHeaderRenderer") {
                (
                    editable
                        .pointer("/header/musicResponsiveHeaderRenderer")
                        .unwrap_or(editable),
                    true,
                )
            } else if let Some(header) = header_entry.get("musicResponsiveHeaderRenderer") {
                (header, false)
            } else {
                (header_entry, false)
            };
        if let Some(title) = header
            .get("title")
            .or_else(|| header_entry.pointer("/header/musicResponsiveHeaderRenderer/title"))
        {
            let name = rt(Some(title));
            let description =
                rt(header.pointer("/description/musicDescriptionShelfRenderer/description"));
            let subtitle = rt(header.get("subtitle"));
            let second_subtitle = rt(header.get("secondSubtitle"));
            let cover = last_thumbnail(
                header
                    .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    .or_else(|| header.pointer("/thumbnail/thumbnails")),
            );
            let (creator, _) = parse_facepile(header.get("facepile"), registry);
            let track_count =
                parse_count_before(&second_subtitle, &["tracks", "track", "songs", "song"])
                    .unwrap_or_else(|| {
                        header
                            .get("stats")
                            .and_then(Value::as_array)
                            .map(|_| 0)
                            .unwrap_or(0)
                    });
            page.detail = Some(PlaylistDetail {
                id: 0,
                name,
                cover_url: cover,
                description,
                create_time: parse_year_after_dot(&subtitle),
                track_update_time: 0,
                creator,
                track_count,
                subscribed: false,
                tracks: Vec::new(),
            });
        }
    }

    // Track shelf: first page uses musicPlaylistShelfRenderer, continuations
    // arrive either under continuationContents or appendContinuationItems.
    let shelf = value
        .pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicPlaylistShelfRenderer")
        .or_else(|| value.pointer("/continuationContents/musicPlaylistShelfContinuation"));
    let (contents, continuations_shelf): (Option<&Vec<Value>>, Option<&Value>) =
        if let Some(shelf) = shelf {
            (shelf.get("contents").and_then(Value::as_array), Some(shelf))
        } else {
            let actions = value
                .pointer(
                    "/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems",
                )
                .and_then(Value::as_array);
            (actions, None)
        };

    if let Some(contents) = contents {
        for entry in contents {
            let Some(row) = entry.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            let fallback = TrackFallback {
                artists: &[],
                album: None,
                track_number: None,
                year: None,
            };
            if let Some(track) = parse_responsive_track(row, fallback, registry, cache) {
                if let Some(set_id) = row
                    .pointer("/playlistItemData/playlistSetVideoId")
                    .and_then(Value::as_str)
                {
                    page.set_video_ids.insert(track.id, set_id.to_string());
                }
                page.track_ids.push(track.id);
                page.tracks.push(track);
            }
        }
    }

    if let Some(shelf) = continuations_shelf {
        page.continuation = shelf_continuation(shelf);
    } else {
        for item in contents.into_iter().flatten().rev() {
            if let Some(token) = item
                .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
                .and_then(Value::as_str)
            {
                page.continuation = Some(token.to_string());
                break;
            }
        }
    }
    page
}

fn parse_facepile(facepile: Option<&Value>, registry: &mut IdRegistry) -> (UserSummary, String) {
    let Some(stack) = facepile.and_then(|value| value.get("avatarStackViewModel")) else {
        return (
            UserSummary {
                id: 0,
                nickname: "YouTube Music".to_string(),
                avatar_url: String::new(),
                vip: VipInfo::default(),
            },
            String::new(),
        );
    };
    let nickname = stack
        .pointer("/text/content")
        .and_then(Value::as_str)
        .unwrap_or("YouTube Music")
        .to_string();
    let avatar_url = stack
        .pointer("/avatars/0/avatarViewModel/image/sources/0/url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let channel_id = stack
        .pointer("/rendererContext/commandContext/onTap/innertubeCommand/browseEndpoint/browseId")
        .and_then(Value::as_str);
    let id = match channel_id {
        Some(channel_id) if !channel_id.is_empty() => registry.user_id(channel_id),
        _ => 0,
    };
    (
        UserSummary {
            id,
            nickname,
            avatar_url,
            vip: VipInfo::default(),
        },
        channel_id.unwrap_or("").to_string(),
    )
}

// ---------------------------------------------------------------------------
// Album
// ---------------------------------------------------------------------------

pub fn album_page(
    value: &Value,
    album_id: u64,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> AlbumDetail {
    let header = value.pointer(
        "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer",
    );
    let title = rt(header.and_then(|header| header.get("title")));
    let artists = header
        .map(|header| runs_artists(header.get("straplineTextOne"), registry))
        .unwrap_or_default();
    let subtitle = rt(header.and_then(|header| header.get("subtitle")));
    let second_subtitle = rt(header.and_then(|header| header.get("secondSubtitle")));
    let year = parse_year_after_dot(&subtitle);
    let cover = last_thumbnail(header.and_then(|header| {
        header
            .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
            .or_else(|| header.pointer("/thumbnail/thumbnails"))
    }));
    let description = rt(header.and_then(|header| {
        header.pointer("/description/musicDescriptionShelfRenderer/description")
    }));
    let track_count = parse_count_before(&second_subtitle, &["songs", "song"])
        .map(|count| count as u32)
        .unwrap_or(0);
    let mut tracks = Vec::new();
    if let Some(rows) = value
        .pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicShelfRenderer/contents")
        .and_then(Value::as_array)
    {
        for entry in rows {
            let Some(row) = entry.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            let track_number = row
                .pointer("/index/runs/0/text")
                .and_then(Value::as_str)
                .and_then(|text| text.trim().parse::<u32>().ok());
            let fallback = TrackFallback {
                artists: &artists,
                album: Some((album_id, &title, &cover)),
                track_number,
                year: (year > 0).then_some(year as u32),
            };
            if let Some(track) = parse_responsive_track(row, fallback, registry, cache) {
                tracks.push(track);
            }
        }
    }
    AlbumDetail {
        id: album_id,
        name: title,
        image_url: cover,
        description,
        artists,
        track_count: if track_count > 0 {
            track_count
        } else {
            tracks.len() as u32
        },
        publish_time: year,
        tracks,
        tags: String::new(),
    }
}

// ---------------------------------------------------------------------------
// Artist
// ---------------------------------------------------------------------------

fn artist_sections(value: &Value) -> Vec<&Value> {
    value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

pub fn artist_detail(
    value: &Value,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> ArtistDetail {
    let header = value
        .get("header")
        .and_then(|header| header.get("musicImmersiveHeaderRenderer"))
        .or_else(|| {
            value.pointer(
                "/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicImmersiveHeaderRenderer",
            )
        });
    let name = rt(header.and_then(|header| header.get("title")));
    let description = rt(header.and_then(|header| header.get("description")));
    let image_url = last_thumbnail(header.and_then(|header| {
        header
            .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
            .or_else(|| header.pointer("/thumbnail/thumbnails"))
    }));
    let followed = header
        .and_then(|header| header.pointer("/subscriptionButton/subscribeButtonRenderer/subscribed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let channel_id = header
        .and_then(|header| header.pointer("/subscriptionButton/subscribeButtonRenderer/channelId"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let artist_id = if channel_id.is_empty() {
        0
    } else {
        registry.artist_id(channel_id)
    };
    let artist_self = ArtistSummary {
        id: artist_id,
        name: name.clone(),
        image_url: image_url.clone(),
    };

    let mut top_tracks = Vec::new();
    let mut album_count = 0u32;
    let mut mv_count = 0u32;
    for (index, section) in artist_sections(value).into_iter().enumerate() {
        if index == 0
            && let Some(rows) = section
                .pointer("/musicShelfRenderer/contents")
                .and_then(Value::as_array)
        {
            for entry in rows {
                let Some(row) = entry.get("musicResponsiveListItemRenderer") else {
                    continue;
                };
                let album = row_flex(row, 3).and_then(|text| runs_album(Some(text), registry));
                let album_ref = album.as_ref().map(|(id, name)| (*id, name.as_str()));
                let artists = [artist_self.clone()];
                let fallback = TrackFallback {
                    artists: &artists,
                    album: album_ref.map(|(id, name)| (id, name, image_url.as_str())),
                    track_number: None,
                    year: None,
                };
                if let Some(track) = parse_responsive_track(row, fallback, registry, cache) {
                    top_tracks.push(track);
                }
            }
            continue;
        }
        if let Some(carousel) = section.get("musicCarouselShelfRenderer") {
            let title = rt(carousel.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title"));
            let count = carousel
                .get("contents")
                .and_then(Value::as_array)
                .map(|items| items.len() as u32)
                .unwrap_or(0);
            if title.contains("Album") || title.contains("Single") || title.contains("EP") {
                album_count = album_count.saturating_add(count);
            } else if title.contains("Video") {
                mv_count = mv_count.saturating_add(count);
            }
        }
    }

    ArtistDetail {
        id: artist_id,
        name,
        image_url,
        description,
        track_count: top_tracks.len() as u32,
        album_count,
        mv_count,
        followed,
        top_tracks,
    }
}

pub fn artist_albums(value: &Value, registry: &mut IdRegistry, limit: u32) -> Vec<AlbumSummary> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for section in artist_sections(value) {
        let Some(carousel) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let title = rt(carousel.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title"));
        if !(title.contains("Album") || title.contains("Single") || title.contains("EP")) {
            continue;
        }
        if let Some(items) = carousel.get("contents").and_then(Value::as_array) {
            for entry in items {
                if let Some(item) = entry.get("musicTwoRowItemRenderer")
                    && let Some(album) = album_summary_from_two_row(item, registry)
                    && seen.insert(album.id)
                {
                    out.push(album);
                    if out.len() as u32 >= limit {
                        return out;
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Radio / next / lyrics
// ---------------------------------------------------------------------------

fn radio_item_track(
    item: &Value,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> Option<Track> {
    let video_id = item.get("videoId").and_then(Value::as_str)?;
    let title = rt(item.get("title"));
    if title.is_empty() {
        return None;
    }
    let mut artists = runs_artists(item.get("longBylineText"), registry);
    if artists.is_empty() {
        artists = runs_artists(item.get("shortBylineText"), registry);
    }
    if artists.is_empty() {
        let byline = rt(item.get("longBylineText"));
        let first = byline.split('•').next().unwrap_or("").trim();
        if !first.is_empty() {
            artists.push(ArtistSummary {
                id: registry.artist_id(&format!("name:{first}")),
                name: first.to_string(),
                image_url: String::new(),
            });
        }
    }
    let thumb = last_thumbnail(item.pointer("/thumbnail/thumbnails"));
    let duration_ms = item
        .pointer("/lengthText/runs/0/text")
        .and_then(Value::as_str)
        .and_then(parse_clock)
        .unwrap_or(0);
    let track = Track {
        id: registry.track_id(video_id),
        title,
        artists,
        album: AlbumSummary {
            image_url: thumb,
            ..Default::default()
        },
        duration_ms,
        availability: TrackAvailability::Free,
        track_number: None,
        year: None,
        genre: None,
        quality_options: Vec::new(),
    };
    push_track_cache(cache, video_id, &track);
    Some(track)
}

pub fn radio_tracks(
    value: &Value,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> Vec<Track> {
    let contents = value
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer/contents")
        .and_then(Value::as_array);
    let Some(contents) = contents else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut tracks = Vec::new();
    for entry in contents {
        let renderer = if let Some(wrapper) = entry.get("playlistPanelVideoWrapperRenderer") {
            wrapper
                .get("primaryRenderer")
                .and_then(|primary| primary.get("playlistPanelVideoRenderer"))
        } else {
            entry.get("playlistPanelVideoRenderer")
        };
        let Some(renderer) = renderer else {
            continue;
        };
        if renderer.get("unplayableText").is_some() {
            continue;
        }
        if let Some(track) = radio_item_track(renderer, registry, cache)
            && seen.insert(track.id)
        {
            tracks.push(track);
        }
    }
    tracks
}

pub fn next_lyrics_browse_id(value: &Value) -> Option<String> {
    let tabs = value
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
        .and_then(Value::as_array)?;
    for tab in tabs {
        let endpoint = tab.pointer("/tabRenderer/endpoint/browseEndpoint");
        let page_type = endpoint
            .and_then(|endpoint| {
                endpoint
                    .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
            })
            .and_then(Value::as_str);
        if page_type == Some("MUSIC_PAGE_TYPE_TRACK_LYRICS")
            && let Some(browse_id) = endpoint
                .and_then(|endpoint| endpoint.get("browseId"))
                .and_then(Value::as_str)
        {
            return Some(browse_id.to_string());
        }
    }
    None
}

pub fn lyrics_from_browse(value: &Value) -> Lyrics {
    let mut shelf: Option<&Value> = None;
    walk(value, &mut |node| {
        if shelf.is_none()
            && let Some(found) = node.get("musicDescriptionShelfRenderer")
        {
            shelf = Some(found);
        }
    });
    let mut lyrics = Lyrics::default();
    let Some(shelf) = shelf else {
        return lyrics;
    };
    let description = shelf.get("description");
    if let Some(runs) = description
        .and_then(|description| description.get("runs"))
        .and_then(Value::as_array)
    {
        let joined: String = runs
            .iter()
            .filter_map(|run| run.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        lyrics.lyric = joined
            .split('\n')
            .map(|line| line.trim_end().to_string())
            .collect();
    } else {
        let text = rt(description);
        if !text.is_empty() {
            lyrics.lyric = text.split('\n').map(str::to_string).collect();
        }
    }
    lyrics
}

// ---------------------------------------------------------------------------
// Suggestions
// ---------------------------------------------------------------------------

pub fn search_suggestions(value: &Value) -> Vec<SearchSuggestion> {
    let mut out = Vec::new();
    walk(value, &mut |node| {
        let Some(section) = node.get("searchSuggestionsSectionRenderer") else {
            return;
        };
        let Some(items) = section.get("contents").and_then(Value::as_array) else {
            return;
        };
        for item in items {
            let text = item
                .pointer("/searchSuggestionRenderer/suggestion")
                .or_else(|| item.pointer("/historySuggestionRenderer/suggestion"));
            let joined = rt(text);
            if joined.is_empty() {
                continue;
            }
            out.push(SearchSuggestion {
                id: fnv1a64(&joined) & 0x7FFF_FFFF_FFFF_FFFF,
                kind: SearchType::Songs,
                title: joined,
                subtitle: String::new(),
            });
        }
    });
    out
}

// ---------------------------------------------------------------------------
// Account
// ---------------------------------------------------------------------------

pub fn account_info(value: &Value, registry: &mut IdRegistry) -> Option<LoginInfo> {
    let mut header: Option<&Value> = None;
    walk(value, &mut |node| {
        if header.is_none()
            && let Some(found) = node.get("activeAccountHeaderRenderer")
        {
            header = Some(found);
        }
    });
    let header = header?;
    let nickname = rt(header.get("accountName"));
    if nickname.is_empty() {
        return None;
    }
    let handle = rt(header.get("channelHandle"));
    let avatar_url = last_thumbnail(header.pointer("/accountPhoto/thumbnails"));
    let identity = if handle.is_empty() {
        nickname.clone()
    } else {
        handle.clone()
    };
    Some(LoginInfo {
        code: 200,
        user_id: registry.user_id(&format!("account:{identity}")),
        nickname,
        avatar_url,
        vip_type: 0,
        vip: VipInfo::default(),
        msg: String::new(),
    })
}

// ---------------------------------------------------------------------------
// Player formats / fallback track metadata
// ---------------------------------------------------------------------------

pub struct ChosenFormat {
    pub url: String,
    pub rate: u32,
    pub size: Option<u64>,
    pub format: String,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub level: NcmQualityLevel,
}

pub enum PlayabilityFailure {
    Authentication(String),
    Unavailable,
}

pub fn playability_failure(value: &Value) -> Option<PlayabilityFailure> {
    let status = value
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("OK");
    if status.eq_ignore_ascii_case("OK") {
        return None;
    }
    let reason = value
        .pointer("/playabilityStatus/reason")
        .and_then(Value::as_str)
        .unwrap_or(status)
        .to_string();
    if status.eq_ignore_ascii_case("LOGIN_REQUIRED") {
        Some(PlayabilityFailure::Authentication(reason))
    } else {
        Some(PlayabilityFailure::Unavailable)
    }
}

fn format_priority(itag: u64) -> u8 {
    match itag {
        140 => 0,
        139 => 1,
        251 => 2,
        250 => 3,
        249 => 4,
        _ => 5,
    }
}

pub fn select_audio_format(value: &Value) -> Option<ChosenFormat> {
    let formats = value
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)?;
    let mut best: Option<(u8, u8, &Value)> = None;
    for (index, format) in formats.iter().enumerate() {
        let mime = format.get("mimeType").and_then(Value::as_str).unwrap_or("");
        if !mime.starts_with("audio/") {
            continue;
        }
        if format
            .get("url")
            .and_then(Value::as_str)
            .is_none_or(|url| url.is_empty())
        {
            continue;
        }
        let itag = format.get("itag").and_then(Value::as_u64).unwrap_or(0);
        let priority = format_priority(itag);
        let mp4 = if mime.contains("mp4") { 0 } else { 1 };
        if best.is_none_or(|(best_priority, best_mp4, _)| {
            (priority, mp4, index) < (best_priority, best_mp4, usize::MAX)
        }) {
            best = Some((priority, mp4, format));
        }
    }
    let (_, _, format) = best?;
    let itag = format.get("itag").and_then(Value::as_u64).unwrap_or(0);
    let mime = format.get("mimeType").and_then(Value::as_str).unwrap_or("");
    let rate = format
        .get("averageBitrate")
        .or_else(|| format.get("bitrate"))
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0);
    let size = format
        .get("contentLength")
        .and_then(|value| {
            value
                .as_str()
                .and_then(|text| text.parse::<u64>().ok())
                .or_else(|| value.as_u64())
        })
        .filter(|value| *value > 0);
    let sample_rate = format.get("audioSampleRate").and_then(|value| {
        value
            .as_str()
            .and_then(|text| text.parse::<u32>().ok())
            .or_else(|| value.as_u64().and_then(|v| u32::try_from(v).ok()))
    });
    let channels = format
        .get("audioChannels")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok());
    let level = if matches!(itag, 140 | 251) {
        NcmQualityLevel::ExHigh
    } else {
        NcmQualityLevel::Standard
    };
    Some(ChosenFormat {
        url: format.get("url")?.as_str()?.to_string(),
        rate,
        size,
        format: if mime.contains("mp4") {
            "mp4".to_string()
        } else {
            "webm".to_string()
        },
        sample_rate,
        channels,
        level,
    })
}

pub fn track_from_player(
    value: &Value,
    registry: &mut IdRegistry,
    cache: &mut TrackCache,
) -> Option<Track> {
    let details = value.get("videoDetails")?;
    let video_id = details.get("videoId").and_then(Value::as_str)?;
    if video_id.is_empty() {
        return None;
    }
    let title = details
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let raw_author = details.get("author").and_then(Value::as_str).unwrap_or("");
    // Art-track uploads live on auto-generated "<Artist> - Topic" channels.
    let author = raw_author.strip_suffix(" - Topic").unwrap_or(raw_author);
    let channel_id = details
        .get("channelId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let thumb = last_thumbnail(details.pointer("/thumbnail/thumbnails"));
    let duration_ms = details
        .get("lengthSeconds")
        .and_then(|value| {
            value
                .as_str()
                .and_then(|text| text.parse::<u64>().ok())
                .or_else(|| value.as_u64())
        })
        .unwrap_or(0)
        .saturating_mul(1000);
    let artists = if author.is_empty() {
        Vec::new()
    } else {
        vec![ArtistSummary {
            id: if channel_id.is_empty() {
                registry.artist_id(&format!("name:{author}"))
            } else {
                registry.artist_id(channel_id)
            },
            name: author.to_string(),
            image_url: String::new(),
        }]
    };
    let track = Track {
        id: registry.track_id(video_id),
        title,
        artists,
        album: AlbumSummary {
            image_url: thumb,
            ..Default::default()
        },
        duration_ms,
        availability: TrackAvailability::Free,
        track_number: None,
        year: None,
        genre: None,
        quality_options: Vec::new(),
    };
    cache.put(video_id, track.clone());
    Some(track)
}

// ---------------------------------------------------------------------------
// OAuth helpers
// ---------------------------------------------------------------------------

pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    pub expires_at: u64,
    pub interval: u64,
}

pub fn parse_device_code(value: &Value) -> Option<DeviceCode> {
    let device_code = value.get("device_code")?.as_str()?.to_string();
    let user_code = value.get("user_code")?.as_str()?.to_string();
    if device_code.is_empty() || user_code.is_empty() {
        return None;
    }
    let verification_url = value
        .get("verification_url")
        .or_else(|| value.get("verification_uri"))
        .and_then(Value::as_str)
        .unwrap_or("https://www.google.com/device")
        .to_string();
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(1800);
    let interval = value.get("interval").and_then(Value::as_u64).unwrap_or(5);
    Some(DeviceCode {
        device_code,
        user_code,
        verification_url,
        expires_at: unix_now().saturating_add(expires_in),
        interval,
    })
}

pub enum TokenPoll {
    Granted {
        access_token: String,
        refresh_token: Option<String>,
        expires_in: u64,
    },
    Pending,
    Denied,
}

pub fn parse_token_poll(value: &Value) -> TokenPoll {
    if let Some(access_token) = value.get("access_token").and_then(Value::as_str)
        && !access_token.is_empty()
    {
        let refresh_token = value
            .get("refresh_token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        let expires_in = value
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(3600);
        return TokenPoll::Granted {
            access_token: access_token.to_string(),
            refresh_token,
            expires_in,
        };
    }
    match value.get("error").and_then(Value::as_str) {
        Some("authorization_pending") | Some("slow_down") => TokenPoll::Pending,
        _ => TokenPoll::Denied,
    }
}

pub fn device_login_qr_url(verification_url: &str, user_code: &str) -> String {
    let separator = if verification_url.contains('?') {
        '&'
    } else {
        '?'
    };
    format!("{verification_url}{separator}user_code={user_code}")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_are_stable_nonzero_and_sign_bit_clear() {
        let mut registry = IdRegistry::in_memory();
        let track = registry.track_id("abc123");
        assert_ne!(track, 0);
        assert_eq!(track & (1 << 63), 0);
        assert_eq!(registry.video_id_for(track), Some("abc123"));
        let playlist = registry.playlist_id("VLPL123");
        assert_eq!(registry.raw_playlist_for(playlist), Some("PL123"));
        assert_eq!(
            registry.raw_playlist_for(PRIVATE_RADAR_PLAYLIST_ID),
            Some("__private_radar__")
        );
        for index in 0..5000 {
            let id = registry.track_id(&format!("vid{index}"));
            assert_ne!(id, 0);
            assert_eq!(id & (1 << 63), 0);
        }
        let vid42 = registry.track_id("vid42");
        assert_eq!(registry.video_id_for(vid42), Some("vid42"));
    }

    #[test]
    fn registry_persists_and_reloads_mapping() {
        let path =
            std::env::temp_dir().join(format!("rustle-ncm-ids-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut registry = IdRegistry::load(&path);
        let id = registry.track_id("persisted");
        registry.persist().unwrap();
        let reloaded = IdRegistry::load(&path);
        assert_eq!(reloaded.video_id_for(id), Some("persisted"));
        let mut reloaded = reloaded;
        assert_eq!(reloaded.track_id("persisted"), id);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn collision_probe_finds_free_id() {
        let mut registry = IdRegistry::in_memory();
        let first = registry.register("a");
        assert_eq!(registry.key_for(first), Some("a"));
        let second = registry.register("b");
        assert_ne!(first, second);
        assert_eq!(registry.key_for(second), Some("b"));
    }

    #[test]
    fn clock_parser_handles_minutes_and_hours() {
        assert_eq!(parse_clock("3:34"), Some(214_000));
        assert_eq!(parse_clock("1:02:03"), Some(3_723_000));
        assert_eq!(parse_clock("Live"), None);
        assert_eq!(parse_clock("3:34 •"), None);
    }

    #[test]
    fn search_song_row_maps_title_artist_album_duration() {
        let value = json!({
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "flexColumns": [
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": {"runs": [
                                                                    {
                                                                        "text": "Song",
                                                                        "navigationEndpoint": {"watchEndpoint": {"videoId": "vid1"}}
                                                                    }
                                                                ]}
                                                            }
                                                        },
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": {"runs": [
                                                                    {
                                                                        "text": "Artist",
                                                                        "navigationEndpoint": {"browseEndpoint": {"browseId": "UCartist"}}
                                                                    },
                                                                    {"text": " • "},
                                                                    {
                                                                        "text": "Album",
                                                                        "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREalbum"}}
                                                                    },
                                                                    {"text": " • "},
                                                                    {"text": "3:34"}
                                                                ]}
                                                            }
                                                        }
                                                    ],
                                                    "playlistItemData": {"videoId": "vid1"},
                                                    "thumbnail": {
                                                        "musicThumbnailRenderer": {
                                                            "thumbnail": {"thumbnails": [{"url": "https://img/1"}]}
                                                        }
                                                    }
                                                }
                                            }],
                                            "continuations": [{"nextContinuationData": {"continuation": "tok"}}]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let mut registry = IdRegistry::in_memory();
        let mut cache = TrackCache::new();
        let page = search_page(&value, SearchType::Songs, &mut registry, &mut cache);
        assert_eq!(page.tracks.len(), 1);
        let track = &page.tracks[0];
        assert_eq!(track.title, "Song");
        assert_eq!(track.duration_ms, 214_000);
        assert_eq!(track.artists[0].name, "Artist");
        assert_eq!(track.artists[0].id, registry.artist_id("UCartist"));
        assert_eq!(track.album.name, "Album");
        assert_eq!(track.album.id, registry.album_id("MPREalbum"));
        assert_eq!(page.continuation.as_deref(), Some("tok"));
        assert!(cache.get("vid1").is_some());
    }

    #[test]
    fn player_format_prefers_140_then_139() {
        let mut value = json!({"streamingData": {"adaptiveFormats": [
            {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "u251", "bitrate": 160000, "audioSampleRate": "48000", "audioChannels": 2},
            {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "u140", "averageBitrate": 129000, "contentLength": "1234", "audioSampleRate": "44100", "audioChannels": 2},
            {"itag": 139, "mimeType": "audio/mp4; codecs=\"mp4a.40.5\"", "url": "u139", "bitrate": 48000}
        ]}});
        let chosen = select_audio_format(&value).unwrap();
        assert_eq!(chosen.url, "u140");
        assert_eq!(chosen.format, "mp4");
        assert_eq!(chosen.level, NcmQualityLevel::ExHigh);
        assert_eq!(chosen.size, Some(1234));
        assert_eq!(chosen.sample_rate, Some(44100));
        value["streamingData"]["adaptiveFormats"]
            .as_array_mut()
            .unwrap()
            .remove(1);
        let chosen = select_audio_format(&value).unwrap();
        assert_eq!(chosen.url, "u139");
        assert_eq!(chosen.level, NcmQualityLevel::Standard);
    }

    #[test]
    fn track_from_player_reads_video_details_and_caches() {
        let value = json!({
            "playabilityStatus": {"status": "OK"},
            "videoDetails": {
                "videoId": "lYBUbBu4W08",
                "title": "Never Gonna Give You Up",
                "lengthSeconds": "213",
                "author": "Rick Astley",
                "channelId": "UCuAXFkgsw1L7xaCfnd5JJOw",
                "thumbnail": {"thumbnails": [
                    {"url": "https://i.ytimg.com/vi/lYBUbBu4W08/default.jpg", "width": 120, "height": 90},
                    {"url": "https://i.ytimg.com/vi/lYBUbBu4W08/maxresdefault.jpg", "width": 1280, "height": 720}
                ]}
            }
        });
        let mut registry = IdRegistry::in_memory();
        let mut cache = TrackCache::new();
        let track = track_from_player(&value, &mut registry, &mut cache).expect("track");
        assert_eq!(track.id, registry.track_id("lYBUbBu4W08"));
        assert_eq!(track.title, "Never Gonna Give You Up");
        assert_eq!(track.duration_ms, 213_000);
        assert_eq!(track.artists.len(), 1);
        assert_eq!(track.artists[0].name, "Rick Astley");
        assert_eq!(
            track.artists[0].id,
            registry.artist_id("UCuAXFkgsw1L7xaCfnd5JJOw")
        );
        assert_eq!(
            track.album.image_url,
            "https://i.ytimg.com/vi/lYBUbBu4W08/maxresdefault.jpg"
        );
        assert_eq!(
            cache.get("lYBUbBu4W08").map(|cached| cached.title),
            Some("Never Gonna Give You Up".to_string())
        );
        assert!(
            track_from_player(
                &json!({"playabilityStatus": {"status": "LOGIN_REQUIRED"}}),
                &mut registry,
                &mut cache
            )
            .is_none()
        );
        let topic = json!({"videoDetails": {
            "videoId": "topic1",
            "title": "Song",
            "author": "Artist - Topic",
            "lengthSeconds": "10"
        }});
        let topic_track = track_from_player(&topic, &mut registry, &mut cache).expect("track");
        assert_eq!(topic_track.artists[0].name, "Artist");
    }

    #[test]
    fn album_page_binds_album_id_on_tracks() {
        let value = json!({
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicResponsiveHeaderRenderer": {
                                            "title": {"runs": [{"text": "Whenever You Need Somebody"}]},
                                            "straplineTextOne": {"runs": [{
                                                "text": "Rick Astley",
                                                "navigationEndpoint": {"browseEndpoint": {"browseId": "UCartist"}}
                                            }]},
                                            "subtitle": {"runs": [{"text": "Album"}, {"text": " • "}, {"text": "1987"}]},
                                            "secondSubtitle": {"runs": [{"text": "10 songs"}, {"text": " • "}, {"text": "40 minutes"}]},
                                            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://img/album"}]}}},
                                            "description": {"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "Debut album"}]}}}
                                        }
                                    }]
                                }
                            }
                        }
                    }],
                    "secondaryContents": {
                        "sectionListRenderer": {
                            "contents": [{
                                "musicShelfRenderer": {
                                    "contents": [{
                                        "musicResponsiveListItemRenderer": {
                                            "index": {"runs": [{"text": "1"}]},
                                            "playlistItemData": {"videoId": "lYBUbBu4W08"},
                                            "flexColumns": [
                                                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Never Gonna Give You Up"}]}}},
                                                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": ""}]}}}
                                            ],
                                            "fixedColumns": [
                                                {"musicResponsiveListItemFixedColumnRenderer": {"text": {"runs": [{"text": "3:34"}]}}}
                                            ],
                                            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://img/track"}]}}}
                                        }
                                    }]
                                }
                            }]
                        }
                    }
                }
            }
        });
        let mut registry = IdRegistry::in_memory();
        let album_id = registry.album_id("MPREb_album");
        let mut cache = TrackCache::new();
        let detail = album_page(&value, album_id, &mut registry, &mut cache);
        assert_eq!(detail.id, album_id);
        assert_eq!(detail.name, "Whenever You Need Somebody");
        assert_eq!(detail.publish_time, 1987);
        assert_eq!(detail.track_count, 10);
        assert_eq!(detail.tracks.len(), 1);
        let track = &detail.tracks[0];
        assert_eq!(track.title, "Never Gonna Give You Up");
        assert_eq!(track.album.id, album_id);
        assert_eq!(track.album.name, "Whenever You Need Somebody");
        assert_eq!(track.album.image_url, "https://img/album");
        assert_eq!(track.track_number, Some(1));
        assert_eq!(track.year, Some(1987));
        assert_eq!(track.artists[0].name, "Rick Astley");
        assert_eq!(track.duration_ms, 214_000);
        assert_eq!(
            cache.get("lYBUbBu4W08").map(|cached| cached.album.id),
            Some(album_id)
        );
    }

    #[test]
    fn device_token_poll_states_map() {
        assert!(matches!(
            parse_token_poll(
                &json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600})
            ),
            TokenPoll::Granted { .. }
        ));
        assert!(matches!(
            parse_token_poll(&json!({"error": "authorization_pending"})),
            TokenPoll::Pending
        ));
        assert!(matches!(
            parse_token_poll(&json!({"error": "access_denied"})),
            TokenPoll::Denied
        ));
        assert_eq!(
            device_login_qr_url("https://www.google.com/device", "ABCD-EFGH"),
            "https://www.google.com/device?user_code=ABCD-EFGH"
        );
    }
}
