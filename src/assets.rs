use std::path::Path;

use sha2::{Digest, Sha256};

/// Files in `public/` whose content decides the asset version. A change to any of them changes
/// `/style.css?v=…` and friends, so a redeploy invalidates every browser cache at once.
const FINGERPRINTED: [&str; 5] = ["style.css", "app.js", "service-worker.js", "favicon.svg", "favicon.ico"];

/// A short content hash of the browser assets, computed once when the application boots.
///
/// The number of cache busters is deliberately small: one version for all assets keeps the view
/// markup simple and guarantees `index.html`, `app.js` and the service worker always agree.
#[derive(Clone, Debug)]
pub struct AssetVersion(String);

impl AssetVersion {
    /// Hashes the assets under `public/`. Missing files are skipped so a partial build still
    /// starts; the version then reflects what is actually served.
    pub fn compute(base_path: &Path) -> Self {
        let public = base_path.join("public");
        let mut hasher = Sha256::new();

        for name in FINGERPRINTED {
            match std::fs::read(public.join(name)) {
                Ok(bytes) => {
                    hasher.update(name.as_bytes());
                    hasher.update((bytes.len() as u64).to_le_bytes());
                    hasher.update(&bytes);
                }
                Err(_) => hasher.update(name.as_bytes()),
            }
        }

        Self(hex::encode(hasher.finalize())[..8].to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Appends the version to a public asset path, e.g. `/style.css?v=3f9a1c0d`.
    pub fn url(&self, path: &str) -> String {
        format!("{path}?v={}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_public(files: &[(&str, &str)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "ferrucia-assets-{}-{}",
            std::process::id(),
            files.len()
        ));
        let public = root.join("public");
        std::fs::create_dir_all(&public).expect("public dir");
        for (name, body) in files {
            std::fs::write(public.join(name), body).expect("asset");
        }
        root
    }

    #[test]
    fn version_is_eight_hex_characters() {
        let root = temp_public(&[("style.css", "a{}"), ("app.js", "b")]);
        let version = AssetVersion::compute(&root);
        assert_eq!(version.as_str().len(), 8);
        assert!(version.as_str().chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(version.url("/style.css"), format!("/style.css?v={}", version.as_str()));
    }

    #[test]
    fn changing_an_asset_changes_the_version() {
        let root = temp_public(&[("style.css", "body{color:red}")]);
        let before = AssetVersion::compute(&root);
        std::fs::write(root.join("public").join("style.css"), "body{color:blue}").expect("asset");
        let after = AssetVersion::compute(&root);

        assert_ne!(before.as_str(), after.as_str());
    }

    #[test]
    fn changing_a_favicon_changes_the_version() {
        let root = temp_public(&[("style.css", "a{}"), ("favicon.svg", "<svg/>"), ("favicon.ico", "old")]);
        let before = AssetVersion::compute(&root);

        std::fs::write(root.join("public").join("favicon.svg"), "<svg><image/></svg>").expect("asset");
        let after_svg = AssetVersion::compute(&root);
        assert_ne!(before.as_str(), after_svg.as_str());

        std::fs::write(root.join("public").join("favicon.ico"), "new").expect("asset");
        let after_ico = AssetVersion::compute(&root);
        assert_ne!(after_svg.as_str(), after_ico.as_str());
    }
}
