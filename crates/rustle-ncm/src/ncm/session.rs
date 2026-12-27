use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::NcmError;

const SESSION_VERSION: u8 = 3;
static SESSION_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Pending Google device-authorization flow. The QR image and the user code
/// are both derived from `user_code`; `device_code` is the polling secret.
#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct PendingLogin {
    #[serde(default)]
    pub device_code: String,
    #[serde(default)]
    pub user_code: String,
    #[serde(default)]
    pub verification_url: String,
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub interval: u64,
}

impl std::fmt::Debug for PendingLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingLogin")
            .field("has_device_code", &!self.device_code.is_empty())
            .field("user_code", &self.user_code)
            .field("verification_url", &self.verification_url)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct SessionState {
    #[serde(default)]
    version: u8,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<PendingLogin>,
}

impl std::fmt::Debug for SessionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionState")
            .field("version", &self.version)
            .field("has_access_token", &!self.access_token.is_empty())
            .field("has_refresh_token", &!self.refresh_token.is_empty())
            .field("expires_at", &self.expires_at)
            .field("has_pending_login", &self.pending.is_some())
            .finish()
    }
}

impl SessionState {
    /// `cookie` is kept only for source compatibility with older callers.
    /// A raw legacy cookie is not a Google OAuth token and is ignored.
    pub(super) fn new(_cookie: Option<String>) -> Self {
        Self {
            version: SESSION_VERSION,
            ..Self::default()
        }
    }

    pub(super) fn load(path: &Path) -> Result<Option<Self>, NcmError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let state = serde_json::from_slice::<Self>(&bytes)?.normalized();
        Ok(Some(state))
    }

    pub(super) fn save(&self, path: &Path) -> Result<(), NcmError> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec(self)?;
        let temp_path = session_temp_path(path);
        let write_result = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp_path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            replace_closed_file(&temp_path, path)
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        write_result?;
        Ok(())
    }

    pub(super) fn has_login(&self) -> bool {
        !self.access_token.trim().is_empty() || !self.refresh_token.trim().is_empty()
    }

    pub(super) fn access_token(&self) -> &str {
        &self.access_token
    }

    pub(super) fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    pub(super) fn needs_refresh(&self, now: u64) -> bool {
        !self.refresh_token.is_empty() && self.expires_at <= now.saturating_add(60)
    }

    pub(super) fn set_tokens(
        &mut self,
        access_token: String,
        refresh_token: Option<String>,
        expires_in: u64,
        now: u64,
    ) {
        self.access_token = access_token;
        if let Some(refresh) = refresh_token.filter(|value| !value.is_empty()) {
            self.refresh_token = refresh;
        }
        self.expires_at = now.saturating_add(expires_in);
        self.pending = None;
    }

    pub(super) fn clear_authenticated_session(&mut self) {
        self.access_token.clear();
        self.refresh_token.clear();
        self.expires_at = 0;
        self.pending = None;
    }

    pub(super) fn pending(&self) -> Option<&PendingLogin> {
        self.pending.as_ref()
    }

    pub(super) fn set_pending(&mut self, pending: PendingLogin) {
        self.pending = Some(pending);
    }

    pub(super) fn clear_pending(&mut self) {
        self.pending = None;
    }

    fn normalized(mut self) -> Self {
        self.version = SESSION_VERSION;
        self
    }
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), NcmError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temp_path = session_temp_path(path);
    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        replace_closed_file(&temp_path, path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_result?;
    Ok(())
}

pub(super) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn session_temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("ncm-session");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let counter = SESSION_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(
        ".{name}.{}.{}.{}.tmp",
        std::process::id(),
        nonce,
        counter
    ))
}

#[cfg(target_os = "windows")]
fn replace_closed_file(temp_path: &Path, final_path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let temp_wide = temp_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let final_wide = final_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    // SAFETY: Both buffers are NUL-terminated and remain valid for the
    // synchronous call. Both files are closed before replacement, and native
    // failure is returned to the caller without exposing either path.
    let moved = unsafe {
        MoveFileExW(
            temp_wide.as_ptr(),
            final_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn replace_closed_file(temp_path: &Path, final_path: &Path) -> io::Result<()> {
    fs::rename(temp_path, final_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_path(name: &str) -> PathBuf {
        let nonce = SESSION_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "rustle-ncm-session-test-{}-{nonce}-{name}.json",
            std::process::id()
        ))
    }

    #[test]
    fn legacy_cookie_file_loads_as_logged_out_and_upgrades_version() {
        let path = test_path("legacy");
        fs::write(&path, br#"{"cookie":"MUSIC_U=login; __csrf=token"}"#).unwrap();

        let state = SessionState::load(&path).unwrap().unwrap();
        assert!(!state.has_login());
        state.save(&path).unwrap();

        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["version"], SESSION_VERSION as u64);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn tokens_round_trip_and_refresh_threshold_is_sixty_seconds() {
        let path = test_path("tokens");
        let mut state = SessionState::new(None);
        state.set_tokens("access".into(), Some("refresh".into()), 3600, 1000);
        assert!(state.has_login());
        assert!(!state.needs_refresh(1000));
        assert!(!state.needs_refresh(4539));
        assert!(state.needs_refresh(4540));
        state.save(&path).unwrap();

        let reloaded = SessionState::load(&path).unwrap().unwrap();
        assert_eq!(reloaded.access_token(), "access");
        assert!(reloaded.has_login());
        assert!(reloaded.needs_refresh(4540));

        let mut state = reloaded;
        state.clear_authenticated_session();
        assert!(!state.has_login());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn refresh_without_new_refresh_token_keeps_existing_one() {
        let mut state = SessionState::new(None);
        state.set_tokens("a1".into(), Some("r1".into()), 100, 0);
        state.set_tokens("a2".into(), None, 200, 10);
        assert_eq!(state.access_token(), "a2");
        assert_eq!(state.refresh_token, "r1");
        assert_eq!(state.expires_at, 210);
    }

    #[test]
    fn atomic_save_replaces_existing_file_without_leaving_temporary_files() {
        let path = test_path("atomic-replace");
        fs::write(&path, br#"{"access_token":"old"}"#).unwrap();
        let mut state = SessionState::new(None);
        state.set_tokens("new".into(), Some("refresh".into()), 60, 0);

        state.save(&path).unwrap();

        let saved = SessionState::load(&path).unwrap().unwrap();
        assert_eq!(saved.access_token(), "new");
        let prefix = format!(".{}.", path.file_name().unwrap().to_string_lossy());
        let temporary_count = path
            .parent()
            .unwrap()
            .read_dir()
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .count();
        assert_eq!(temporary_count, 0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn debug_projection_contains_no_session_values() {
        let mut state = SessionState::new(None);
        state.set_tokens(
            "super-secret-access".into(),
            Some("super-secret-refresh".into()),
            60,
            0,
        );
        state.set_pending(PendingLogin {
            device_code: "device-secret".into(),
            user_code: "ABCD-EFGH".into(),
            verification_url: "https://www.google.com/device".into(),
            expires_at: 60,
            interval: 5,
        });
        let debug = format!("{state:?}");
        assert!(!debug.contains("super-secret"));
        assert!(!debug.contains("device-secret"));
        assert!(!debug.contains("ABCD-EFGH"));
    }
}
