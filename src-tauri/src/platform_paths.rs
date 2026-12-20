use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// Application data directory identifier shared with existing Tauri installs
/// (`tauri.conf.json` `"identifier": "com.collection.note"`).
pub const APP_IDENTIFIER: &str = "com.collection.note";

/// Cross-platform filesystem locations for Collectives persistent state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    /// Detect the standard OS application data directory for the current platform:
    /// - Windows: `%APPDATA%\com.collection.note` (fallback `%USERPROFILE%\AppData\Roaming\com.collection.note`)
    /// - Linux: `$XDG_DATA_HOME/com.collection.note` (when absolute) else `$HOME/.local/share/com.collection.note`
    /// - Other Unix: `$HOME/Library/Application Support/com.collection.note` (macOS) or `$HOME/.local/share/com.collection.note`
    pub fn detect() -> Result<Self, String> {
        #[cfg(target_os = "windows")]
        {
            resolve_windows(std::env::var_os("APPDATA"), std::env::var_os("USERPROFILE"))
                .map(Self::from_root)
        }
        #[cfg(target_os = "linux")]
        {
            resolve_linux(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
                .map(Self::from_root)
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            resolve_other_unix(std::env::var_os("HOME"), cfg!(target_os = "macos"))
                .map(Self::from_root)
        }
    }

    /// Construct `AppPaths` anchored at an explicit root directory (tests, portable mode, or Tauri wrapper).
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Resolve `AppPaths` via a Tauri `AppHandle` when `tauri-runtime` is enabled.
    #[cfg(feature = "tauri-runtime")]
    pub fn from_app(app: &tauri::AppHandle) -> Result<Self, String> {
        use tauri::Manager;
        let app_data = app
            .path()
            .app_data_dir()
            .map_err(|error| format!("Failed to get app data directory: {error}"))?;
        Ok(Self::from_root(app_data))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn collections_dir(&self) -> PathBuf {
        self.root.join(".collections")
    }

    pub fn ensure_collections_dir(&self) -> Result<PathBuf, String> {
        let dir = self.collections_dir();
        if !dir.exists() {
            fs::create_dir_all(&dir)
                .map_err(|error| format!("Failed to create collections directory: {error}"))?;
        }
        Ok(dir)
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn fonts_dir(&self) -> PathBuf {
        self.root.join("fonts")
    }

    pub fn ui_state_dir(&self) -> PathBuf {
        self.root.join("ui-state")
    }

    pub fn metadata_db_path(&self) -> PathBuf {
        self.collections_dir().join("metadata-v1.sqlite")
    }

    pub fn templates_db_path(&self) -> PathBuf {
        self.root.join("custom-templates.sqlite")
    }

    pub fn quick_notes_db_path(&self) -> PathBuf {
        self.root.join("quick-notes.sqlite")
    }

    pub fn legacy_link_index_db_path(&self) -> PathBuf {
        self.root.join("link-index.db")
    }
}

#[allow(dead_code)]
pub(crate) fn resolve_windows(
    appdata: Option<OsString>,
    userprofile: Option<OsString>,
) -> Result<PathBuf, String> {
    if let Some(dir) = appdata.filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(dir).join(APP_IDENTIFIER));
    }
    if let Some(profile) = userprofile.filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(profile)
            .join("AppData")
            .join("Roaming")
            .join(APP_IDENTIFIER));
    }
    Err(
        "Could not determine Windows application data directory (APPDATA and USERPROFILE unset)"
            .into(),
    )
}

#[allow(dead_code)]
pub(crate) fn resolve_linux(
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, String> {
    if let Some(xdg) = xdg_data_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(&xdg);
        if path.is_absolute() || xdg.to_string_lossy().starts_with('/') {
            return Ok(path.join(APP_IDENTIFIER));
        }
    }
    if let Some(home_dir) = home.filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(home_dir)
            .join(".local")
            .join("share")
            .join(APP_IDENTIFIER));
    }
    Err(
        "Could not determine Linux application data directory (XDG_DATA_HOME and HOME unset)"
            .into(),
    )
}

#[allow(dead_code)]
pub(crate) fn resolve_other_unix(
    home: Option<OsString>,
    is_macos: bool,
) -> Result<PathBuf, String> {
    let home_dir = home.filter(|value| !value.is_empty()).ok_or_else(|| {
        "Could not determine Unix application data directory (HOME unset)".to_string()
    })?;
    let base = PathBuf::from(home_dir);
    if is_macos {
        Ok(base
            .join("Library")
            .join("Application Support")
            .join(APP_IDENTIFIER))
    } else {
        Ok(base.join(".local").join("share").join(APP_IDENTIFIER))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_appdata_with_userprofile_fallback() {
        let primary = resolve_windows(
            Some(OsString::from(r"C:\Users\alice\AppData\Roaming")),
            Some(OsString::from(r"C:\Users\alice")),
        )
        .unwrap();
        assert_eq!(
            primary,
            PathBuf::from(r"C:\Users\alice\AppData\Roaming").join(APP_IDENTIFIER)
        );

        let fallback = resolve_windows(None, Some(OsString::from(r"C:\Users\alice"))).unwrap();
        assert_eq!(
            fallback,
            PathBuf::from(r"C:\Users\alice")
                .join("AppData")
                .join("Roaming")
                .join(APP_IDENTIFIER)
        );

        assert!(resolve_windows(None, None).is_err());
    }

    #[test]
    fn resolves_linux_xdg_and_home_fallback() {
        let xdg = resolve_linux(
            Some(OsString::from("/var/lib/alice-data")),
            Some(OsString::from("/home/alice")),
        )
        .unwrap();
        assert_eq!(
            xdg,
            PathBuf::from("/var/lib/alice-data").join(APP_IDENTIFIER)
        );

        // Relative XDG_DATA_HOME must be ignored per XDG Base Directory specification.
        let relative_ignored = resolve_linux(
            Some(OsString::from("relative/path")),
            Some(OsString::from("/home/alice")),
        )
        .unwrap();
        assert_eq!(
            relative_ignored,
            PathBuf::from("/home/alice")
                .join(".local")
                .join("share")
                .join(APP_IDENTIFIER)
        );

        assert!(resolve_linux(None, None).is_err());
    }

    #[test]
    fn resolves_other_unix_and_subpaths() {
        let mac = resolve_other_unix(Some(OsString::from("/Users/alice")), true).unwrap();
        assert_eq!(
            mac,
            PathBuf::from("/Users/alice")
                .join("Library")
                .join("Application Support")
                .join(APP_IDENTIFIER)
        );

        let bsd = resolve_other_unix(Some(OsString::from("/home/alice")), false).unwrap();
        assert_eq!(
            bsd,
            PathBuf::from("/home/alice")
                .join(".local")
                .join("share")
                .join(APP_IDENTIFIER)
        );

        let paths = AppPaths::from_root("/tmp/collectives-test");
        assert_eq!(
            paths.collections_dir(),
            PathBuf::from("/tmp/collectives-test/.collections")
        );
        assert_eq!(
            paths.settings_path(),
            PathBuf::from("/tmp/collectives-test/settings.json")
        );
        assert_eq!(
            paths.fonts_dir(),
            PathBuf::from("/tmp/collectives-test/fonts")
        );
        assert_eq!(
            paths.ui_state_dir(),
            PathBuf::from("/tmp/collectives-test/ui-state")
        );
        assert_eq!(
            paths.metadata_db_path(),
            PathBuf::from("/tmp/collectives-test/.collections/metadata-v1.sqlite")
        );
        assert_eq!(
            paths.templates_db_path(),
            PathBuf::from("/tmp/collectives-test/custom-templates.sqlite")
        );
        assert_eq!(
            paths.quick_notes_db_path(),
            PathBuf::from("/tmp/collectives-test/quick-notes.sqlite")
        );
    }
}
