use serde::{Deserialize, Serialize};

/// Metadata about a comic archive, such as title, author, web archive flag, and optional page comments.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Metadata {
    /// The title of the comic.
    pub title: String,
    /// The author of the comic.
    pub author: String,
    /// Whether this archive is a web archive (uses external URLs).
    pub web_archive: bool,
    /// Optional comments for each page.
    #[serde(default)]
    pub comments: Option<Vec<String>>,
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: "Unknown".to_string(),
            author: "Unknown".to_string(),
            web_archive: false,
            comments: None,
        }
    }
}

/// A list of external page URLs for web archives.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExternalPages {
    /// URLs of external pages (images).
    pub urls: Vec<String>,
}

impl Default for ExternalPages {
    fn default() -> Self {
        Self { urls: Vec::new() }
    }
}

/// Which first spread to use in dual-page mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
pub enum SpreadAlignment {
    /// Pair pages 1-2, 3-4, and so on.
    #[default]
    #[serde(rename = "1-2")]
    Pages1And2,
    /// Leave page 1 by itself, then pair pages 2-3, 4-5, and so on.
    #[serde(rename = "2-3")]
    Pages2And3,
}

impl SpreadAlignment {
    /// Find the first page of the spread containing the given zero-based page.
    pub fn spread_start(self, page: usize) -> usize {
        match self {
            Self::Pages1And2 => page / 2 * 2,
            Self::Pages2And3 if page > 0 => 1 + (page - 1) / 2 * 2,
            Self::Pages2And3 => 0,
        }
    }

    /// Whether a page index begins a pair for this alignment.
    pub fn is_spread_start(self, page: usize) -> bool {
        match self {
            Self::Pages1And2 => page % 2 == 0,
            Self::Pages2And3 => page > 0 && (page - 1) % 2 == 0,
        }
    }
}

/// Per-comic reading preferences stored in its manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ReadingSettings {
    /// Whether to display matching pages as a spread.
    pub dual_page_mode: bool,
    /// Which pages make up the first spread.
    pub spread_alignment: SpreadAlignment,
    /// Whether pages are read from right to left.
    pub right_to_left: bool,
}

/// The manifest for a comic archive, containing metadata, reading preferences, and external pages.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Manifest {
    /// Manifest format version.
    #[serde(default = "Manifest::default_version")]
    pub version: u32,
    /// Metadata for the archive, including comments.
    pub meta: Metadata,
    /// Optional per-comic reader preferences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<ReadingSettings>,
    /// Optional list of external pages (for web archives).
    pub external_pages: Option<ExternalPages>,
}

impl Manifest {
    /// The default manifest version.
    pub fn default_version() -> u32 {
        1
    }

    /// Convert an old manifest (without version/comments) to the new format.
    pub fn upgrade_from_v0_to_v1(toml_str: &str) -> Result<Manifest, toml::de::Error> {
        let mut manifest: Manifest = toml::from_str(toml_str)?;
        if manifest.version == 0 {
            manifest.version = Manifest::default_version();
        }
        if manifest.meta.comments.is_none() {
            manifest.meta.comments = None;
        }
        Ok(manifest)
    }
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            version: Manifest::default_version(),
            meta: Metadata::default(),
            reading: None,
            external_pages: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Manifest, ReadingSettings, SpreadAlignment};

    #[test]
    fn older_manifests_default_without_reading_preferences() {
        let manifest: Manifest = toml::from_str(
            r#"
                [meta]
                title = "Comic"
                author = "Author"
                web_archive = false
            "#,
        )
        .unwrap();

        assert!(manifest.reading.is_none());
    }

    #[test]
    fn reading_preferences_round_trip_in_manifest() {
        let manifest = Manifest {
            reading: Some(ReadingSettings {
                dual_page_mode: true,
                spread_alignment: SpreadAlignment::Pages2And3,
                right_to_left: true,
            }),
            ..Manifest::default()
        };

        let serialized = toml::to_string(&manifest).unwrap();
        let parsed: Manifest = toml::from_str(&serialized).unwrap();

        assert_eq!(parsed.reading, manifest.reading);
    }

    #[test]
    fn spread_alignment_maps_pages_to_spreads() {
        assert_eq!(SpreadAlignment::Pages1And2.spread_start(3), 2);
        assert_eq!(SpreadAlignment::Pages2And3.spread_start(0), 0);
        assert_eq!(SpreadAlignment::Pages2And3.spread_start(3), 3);
        assert!(SpreadAlignment::Pages2And3.is_spread_start(1));
        assert!(!SpreadAlignment::Pages2And3.is_spread_start(0));
    }
}
