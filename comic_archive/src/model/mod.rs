use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Metadata about a comic archive, such as title, author, and optional comments.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Metadata {
    /// The title of the comic.
    pub title: String,
    /// The author of the comic.
    pub author: String,
    /// Optional series name.
    #[serde(default)]
    pub series: String,
    /// Optional publisher or imprint.
    #[serde(default)]
    pub publisher: String,
    /// Optional volume number.
    #[serde(default)]
    pub volume: Option<u32>,
    /// Optional issue number or identifier.
    #[serde(default)]
    pub issue: String,
    /// Optional publication year.
    #[serde(default)]
    pub year: Option<u16>,
    /// Optional language code or name.
    #[serde(default)]
    pub language: String,
    /// Optional synopsis or description.
    #[serde(default)]
    pub description: String,
    /// Optional genres.
    #[serde(default)]
    pub genres: Vec<String>,
    /// Optional user-defined tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Legacy flag retained while reading older manifests.
    #[serde(default, skip_serializing_if = "is_false")]
    pub web_archive: bool,
    /// Optional comments for each page.
    #[serde(default)]
    pub comments: Option<Vec<String>>,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: "Unknown".to_string(),
            author: "Unknown".to_string(),
            series: String::new(),
            publisher: String::new(),
            volume: None,
            issue: String::new(),
            year: None,
            language: String::new(),
            description: String::new(),
            genres: Vec::new(),
            tags: Vec::new(),
            web_archive: false,
            comments: None,
        }
    }
}

/// A legacy list of external page URLs.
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
    /// Number of spreads needed to display the given number of pages.
    pub fn spread_count(self, page_count: usize) -> usize {
        match self {
            Self::Pages1And2 => page_count.div_ceil(2),
            Self::Pages2And3 if page_count > 0 => 1 + (page_count - 1).div_ceil(2),
            Self::Pages2And3 => 0,
        }
    }

    /// Find the first page of the spread containing the given zero-based page.
    pub fn spread_start(self, page: usize) -> usize {
        match self {
            Self::Pages1And2 => page / 2 * 2,
            Self::Pages2And3 if page > 0 => 1 + (page - 1) / 2 * 2,
            Self::Pages2And3 => 0,
        }
    }

    /// Find the first page in the spread at the given zero-based spread index.
    pub fn page_at_spread(self, spread: usize) -> usize {
        match self {
            Self::Pages1And2 => spread * 2,
            Self::Pages2And3 if spread > 0 => 1 + (spread - 1) * 2,
            Self::Pages2And3 => 0,
        }
    }

    /// Find the spread index containing the given zero-based page.
    pub fn spread_index(self, page: usize) -> usize {
        match self {
            Self::Pages1And2 => page / 2,
            Self::Pages2And3 if page > 0 => (page + 1) / 2,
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

/// How dual-page spreads are selected for a comic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpreadMode {
    /// Pair pages according to the selected spread alignment.
    #[default]
    Aligned,
    /// Pair only pages explicitly marked with `stitch_with_next`.
    Custom,
}

/// Per-comic reading preferences stored in its manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ReadingSettings {
    /// Whether to display matching pages as a spread.
    pub dual_page_mode: bool,
    /// Whether page pairs follow an alignment or explicit page metadata.
    pub spread_mode: SpreadMode,
    /// Which pages make up the first spread.
    pub spread_alignment: SpreadAlignment,
    /// Per-comic reading direction; `None` uses the application preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_to_left: Option<bool>,
}

/// Source and descriptive metadata for an individual comic page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct PageMetadata {
    /// Local archive-relative path or an HTTP(S) image URL.
    #[serde(rename = "source", alias = "filename")]
    pub filename: String,
    /// Optional page title.
    pub title: String,
    /// Optional notes or caption for this page.
    pub note: String,
    /// Optional page-specific tags.
    pub tags: Vec<String>,
    /// Whether this page should be stitched together with the following page.
    pub stitch_with_next: bool,
    /// Keep a remote page's downloaded image bytes inside this comic.
    #[serde(default, skip_serializing_if = "is_false")]
    pub store_locally: bool,
}

/// The manifest for a comic archive, containing metadata, page order, and reading preferences.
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
    /// Pages in reading order, with optional per-image metadata.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<PageMetadata>,
    /// Legacy list of external pages, migrated into `pages` when loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_pages: Option<ExternalPages>,
}

impl Manifest {
    /// The default manifest version.
    pub fn default_version() -> u32 {
        1
    }

    /// Move URLs from the legacy archive-wide list into per-page metadata.
    pub fn migrate_legacy_external_pages(&mut self) {
        if let Some(external_pages) = self.external_pages.take() {
            for url in external_pages.urls {
                if !self.pages.iter().any(|page| page.filename == url) {
                    self.pages.push(PageMetadata {
                        filename: url,
                        ..PageMetadata::default()
                    });
                }
            }
        }
        self.meta.web_archive = false;
    }

    /// Whether at least one page is backed by an HTTP(S) URL.
    pub fn has_remote_pages(&self) -> bool {
        self.pages
            .iter()
            .any(|page| is_remote_source(&page.filename))
    }

    /// Order available filenames using the manifest page order, then append new files.
    pub fn order_filenames(&self, filenames: Vec<String>) -> Vec<String> {
        let mut remaining = filenames;
        let mut ordered = Vec::with_capacity(remaining.len());
        for page in &self.pages {
            if let Some(position) = remaining
                .iter()
                .position(|filename| filename == &page.filename)
            {
                ordered.push(remaining.remove(position));
            }
        }
        ordered.extend(remaining);
        ordered
    }

    /// Add missing page records and remove records for files no longer present.
    pub fn synchronize_pages(&mut self, filenames: &[String]) {
        let filenames_set: std::collections::HashSet<&str> =
            filenames.iter().map(String::as_str).collect();
        self.pages
            .retain(|page| filenames_set.contains(page.filename.as_str()));

        for filename in filenames {
            if !self.pages.iter().any(|page| page.filename == *filename) {
                self.pages.push(PageMetadata {
                    filename: filename.clone(),
                    ..PageMetadata::default()
                });
            }
        }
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
        manifest.migrate_legacy_external_pages();
        Ok(manifest)
    }
}

/// Whether a page source is an HTTP or HTTPS URL.
pub fn is_remote_source(source: &str) -> bool {
    reqwest::Url::parse(source).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

/// Archive entry used for a page's optional local image snapshot.
pub fn remote_page_snapshot_path(source: &str) -> String {
    hidden_asset_path("._pages", source, "bin")
}

/// Archive entry used for a page's persistent thumbnail.
pub fn remote_page_thumbnail_path(source: &str) -> String {
    hidden_asset_path("._thumbs", source, "jpg")
}

fn hidden_asset_path(directory: &str, source: &str, extension: &str) -> String {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    format!("{directory}/{:016x}.{extension}", hasher.finish())
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            version: Manifest::default_version(),
            meta: Metadata::default(),
            reading: None,
            pages: Vec::new(),
            external_pages: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Manifest, PageMetadata, ReadingSettings, SpreadAlignment, SpreadMode};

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
                spread_mode: SpreadMode::Aligned,
                spread_alignment: SpreadAlignment::Pages2And3,
                right_to_left: Some(true),
            }),
            ..Manifest::default()
        };

        let serialized = toml::to_string(&manifest).unwrap();
        let parsed: Manifest = toml::from_str(&serialized).unwrap();

        assert_eq!(parsed.reading, manifest.reading);
    }

    #[test]
    fn reading_direction_distinguishes_unspecified_from_explicit_left_to_right() {
        let unspecified: ReadingSettings = toml::from_str("dual_page_mode = true").unwrap();
        let explicit_left_to_right: ReadingSettings =
            toml::from_str("right_to_left = false").unwrap();

        assert_eq!(unspecified.right_to_left, None);
        assert_eq!(explicit_left_to_right.right_to_left, Some(false));
        assert!(
            !toml::to_string(&unspecified)
                .unwrap()
                .contains("right_to_left")
        );
        assert!(
            toml::to_string(&explicit_left_to_right)
                .unwrap()
                .contains("right_to_left = false")
        );
    }

    #[test]
    fn spread_alignment_maps_pages_to_spreads() {
        assert_eq!(SpreadAlignment::Pages1And2.spread_start(3), 2);
        assert_eq!(SpreadAlignment::Pages2And3.spread_start(0), 0);
        assert_eq!(SpreadAlignment::Pages2And3.spread_start(3), 3);
        assert!(SpreadAlignment::Pages2And3.is_spread_start(1));
        assert!(!SpreadAlignment::Pages2And3.is_spread_start(0));
        assert_eq!(SpreadAlignment::Pages1And2.spread_count(5), 3);
        assert_eq!(SpreadAlignment::Pages2And3.spread_count(5), 3);
        assert_eq!(SpreadAlignment::Pages2And3.page_at_spread(2), 3);
        assert_eq!(SpreadAlignment::Pages2And3.spread_index(4), 2);
    }

    #[test]
    fn page_metadata_controls_order_and_round_trips() {
        let manifest = Manifest {
            pages: vec![
                PageMetadata {
                    filename: "second.png".into(),
                    note: "A note".into(),
                    stitch_with_next: true,
                    ..PageMetadata::default()
                },
                PageMetadata {
                    filename: "first.png".into(),
                    ..PageMetadata::default()
                },
            ],
            ..Manifest::default()
        };
        assert_eq!(
            manifest.order_filenames(vec![
                "first.png".into(),
                "second.png".into(),
                "third.png".into()
            ]),
            vec!["second.png", "first.png", "third.png"]
        );

        let serialized = toml::to_string(&manifest).unwrap();
        let parsed: Manifest = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.pages, manifest.pages);
    }

    #[test]
    fn custom_spread_metadata_round_trips_and_defaults_to_aligned() {
        let manifest: Manifest = toml::from_str(
            r#"
                [meta]
                title = "Comic"
                author = "Author"
                web_archive = false

                [reading]
                dual_page_mode = true
                spread_mode = "custom"

                [[pages]]
                filename = "page-1.jpg"
                stitch_with_next = true
            "#,
        )
        .unwrap();

        assert_eq!(manifest.reading.unwrap().spread_mode, SpreadMode::Custom);
        assert!(manifest.pages[0].stitch_with_next);

        let old_reading: ReadingSettings = toml::from_str("dual_page_mode = true").unwrap();
        assert_eq!(old_reading.spread_mode, SpreadMode::Aligned);
    }

    #[test]
    fn legacy_page_filenames_and_external_urls_migrate_to_sources() {
        let manifest = Manifest::upgrade_from_v0_to_v1(
            r#"
                [meta]
                title = "Mixed comic"
                author = "Author"
                web_archive = true

                [[pages]]
                filename = "local.jpg"

                [external_pages]
                urls = ["https://example.com/remote.jpg"]
            "#,
        )
        .unwrap();

        assert_eq!(
            manifest
                .pages
                .iter()
                .map(|page| page.filename.as_str())
                .collect::<Vec<_>>(),
            ["local.jpg", "https://example.com/remote.jpg"]
        );
        assert!(manifest.external_pages.is_none());
        assert!(!manifest.meta.web_archive);
        assert!(manifest.has_remote_pages());

        let serialized = toml::to_string(&manifest).unwrap();
        assert!(serialized.contains("source = \"local.jpg\""));
        assert!(!serialized.contains("filename = "));
        assert!(!serialized.contains("web_archive"));
        assert!(!serialized.contains("external_pages"));
    }

    #[test]
    fn remote_local_copy_setting_round_trips_and_defaults_off() {
        let defaults: PageMetadata = toml::from_str("source = \"page.jpg\"").unwrap();
        assert!(!defaults.store_locally);

        let page: PageMetadata =
            toml::from_str("source = \"https://example.com/page.jpg\"\nstore_locally = true")
                .unwrap();
        assert!(page.store_locally);
        let serialized = toml::to_string(&page).unwrap();
        assert!(serialized.contains("source = \"https://example.com/page.jpg\""));
        assert!(serialized.contains("store_locally = true"));
    }
}
