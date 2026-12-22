use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// Embedded Collectives SVG brand logo.
pub const LOGO_SVG: &[u8] = include_bytes!("../assets/logo.svg");

/// Embedded VS Code Seti file-type icon metadata JSON.
pub const VSCODE_SETI_JSON: &str = include_str!("../assets/file-types/vscode-seti.json");

/// Embedded Seti WOFF icon font bytes.
pub const SETI_WOFF: &[u8] = include_bytes!("../assets/file-types/seti.woff");

const CUSTOM_ASSETS: &[(&str, &[u8])] = &[
    ("brand/logo.svg", LOGO_SVG),
    ("file-types/vscode-seti.json", VSCODE_SETI_JSON.as_bytes()),
    ("file-types/seti.woff", SETI_WOFF),
];

/// Asset source combining Collectives brand/file-type assets with `gpui-kit`'s complete Lucide icon catalog.
#[derive(Debug, Default, Clone, Copy)]
pub struct CollectivesAssets;

impl AssetSource for CollectivesAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = CUSTOM_ASSETS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit::assets::AllAssets.list(path)?;
        for (name, _) in CUSTOM_ASSETS {
            if path.is_empty() || name.starts_with(path) {
                items.push(SharedString::from(*name));
            }
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_brand_and_seti_assets() {
        let assets = CollectivesAssets;
        let logo = assets
            .load("brand/logo.svg")
            .unwrap()
            .expect("logo.svg present");
        assert!(std::str::from_utf8(&logo).unwrap().contains("<svg"));

        let seti_json = assets
            .load("file-types/vscode-seti.json")
            .unwrap()
            .expect("vscode-seti.json present");
        let parsed: serde_json::Value = serde_json::from_slice(&seti_json).unwrap();
        assert!(parsed.get("iconDefinitions").is_some());

        let woff = assets
            .load("file-types/seti.woff")
            .unwrap()
            .expect("seti.woff present");
        assert_eq!(&woff[0..4], b"wOFF");
    }

    #[test]
    fn loads_all_lucide_icons_used_by_collectives() {
        use gpui_kit::assets::IconName;

        let assets = CollectivesAssets;
        for icon in [
            IconName::CircleAlert,
            IconName::FileText,
            IconName::Folder,
            IconName::Info,
            IconName::List,
            IconName::Monitor,
            IconName::Moon,
            IconName::Plus,
            IconName::Search,
            IconName::SquarePen,
            IconName::Sun,
            IconName::Trash,
            IconName::TriangleAlert,
            IconName::X,
        ] {
            let path = icon.path();
            let loaded = assets
                .load(path.as_ref())
                .unwrap_or_else(|e| panic!("failed to load {path}: {e}"));
            assert!(loaded.is_some(), "missing icon asset: {path}");
        }
    }
}
