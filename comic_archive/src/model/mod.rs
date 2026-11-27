use serde::{Deserialize, Deserializer, Serialize};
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
    /// Pair only page-number pairs listed in the manifest's `stitches` array.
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
    /// Legacy stitch marker, consumed when loading older manifests.
    #[serde(default, skip_serializing)]
    pub stitch_with_next: bool,
    /// Keep a remote page's downloaded image bytes inside this comic.
    #[serde(default, skip_serializing_if = "is_false")]
    pub store_locally: bool,
}

/// The manifest for a comic archive, containing metadata, page order, and reading preferences.
#[derive(Debug, Clone, Serialize)]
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
    /// One-based page-number pairs to display together, such as `[[2, 3], [6, 7]]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stitches: Vec<[usize; 2]>,
    /// Legacy list of external pages, migrated into `pages` when loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_pages: Option<ExternalPages>,
}

#[derive(Deserialize)]
struct ManifestFields {
    #[serde(default = "Manifest::default_version")]
    version: u32,
    meta: Metadata,
    #[serde(default)]
    reading: Option<ReadingSettings>,
    #[serde(default)]
    pages: Vec<PageMetadata>,
    #[serde(default)]
    stitches: Option<Vec<[usize; 2]>>,
    #[serde(default)]
    external_pages: Option<ExternalPages>,
}

impl<'de> Deserialize<'de> for Manifest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let fields = ManifestFields::deserialize(deserializer)?;
        let mut pages = fields.pages;
        let has_explicit_stitches = fields.stitches.is_some();
        let stitches = fields.stitches.unwrap_or_else(|| {
            let mut stitches = Vec::new();
            let mut page_index = 0;
            while page_index + 1 < pages.len() {
                if pages[page_index].stitch_with_next {
                    stitches.push([page_index + 1, page_index + 2]);
                    page_index += 2;
                } else {
                    page_index += 1;
                }
            }
            stitches
        });
        if has_explicit_stitches {
            for page in &mut pages {
                page.stitch_with_next = false;
            }
        }

        let mut manifest = Self {
            version: fields.version.max(Self::default_version()),
            meta: fields.meta,
            reading: fields.reading,
            pages,
            stitches,
            external_pages: fields.external_pages,
        };
        manifest.normalize_stitches();
        Ok(manifest)
    }
}

impl Manifest {
    /// The default manifest version.
    pub fn default_version() -> u32 {
        2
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

    /// Whether a zero-based page position starts a custom stitch pair.
    pub fn has_stitch_start(&self, page_index: usize) -> bool {
        let Some(first_page) = page_index.checked_add(1) else {
            return false;
        };
        let Some(second_page) = first_page.checked_add(1) else {
            return false;
        };
        self.stitches.contains(&[first_page, second_page])
    }

    /// Add or remove a pair starting at a zero-based page position.
    pub fn set_stitch(&mut self, page_index: usize, enabled: bool) -> Result<(), &'static str> {
        let Some(first_page) = page_index.checked_add(1) else {
            return Err("The selected page cannot be stitched.");
        };
        let Some(second_page) = first_page.checked_add(1) else {
            return Err("The selected page cannot be stitched.");
        };
        let pair = [first_page, second_page];
        if !enabled {
            self.stitches.retain(|existing| *existing != pair);
            self.normalize_stitches();
            return Ok(());
        }
        let second_page_index = page_index + 1;
        if second_page_index >= self.pages.len() {
            return Err("There is no following page to stitch.");
        }

        if self.stitches.contains(&pair) {
            return Ok(());
        }
        if self
            .stitches
            .iter()
            .any(|existing| existing[0] <= second_page && first_page <= existing[1])
        {
            return Err("Stitch pairs cannot overlap.");
        }
        self.stitches.push(pair);
        self.normalize_stitches();
        Ok(())
    }

    /// Reconcile custom stitch positions after the page list changes.
    pub fn normalize_stitches(&mut self) {
        let mut requested_starts = self
            .stitches
            .iter()
            .filter_map(|[first, second]| {
                (first.checked_add(1) == Some(*second) && *first > 0).then_some(*first)
            })
            .collect::<Vec<_>>();
        requested_starts.sort_unstable();
        requested_starts.dedup();
        let mut normalized = Vec::new();
        let mut last_page = 0;
        for first_page in requested_starts {
            if first_page > last_page {
                let second_page = first_page + 1;
                normalized.push([first_page, second_page]);
                last_page = second_page;
            }
        }
        self.stitches = normalized;
    }

    /// Convert legacy page markers using the archive's effective page order.
    pub fn migrate_legacy_stitches(&mut self, filenames: &[String]) {
        let marked_pages = self
            .pages
            .iter()
            .filter(|page| page.stitch_with_next)
            .map(|page| page.filename.as_str())
            .collect::<std::collections::HashSet<_>>();
        if marked_pages.is_empty() {
            return;
        }

        let mut filenames = filenames.to_vec();
        for page in &self.pages {
            if is_remote_source(&page.filename) && !filenames.contains(&page.filename) {
                filenames.push(page.filename.clone());
            }
        }
        let filenames = self.order_filenames(filenames);
        let mut stitches = Vec::new();
        let mut page_index = 0;
        while page_index + 1 < filenames.len() {
            if marked_pages.contains(filenames[page_index].as_str())
                && !is_gif_page_source(&filenames[page_index])
                && !is_gif_page_source(&filenames[page_index + 1])
            {
                stitches.push([page_index + 1, page_index + 2]);
                page_index += 2;
            } else {
                page_index += 1;
            }
        }
        self.stitches = stitches;
        for page in &mut self.pages {
            page.stitch_with_next = false;
        }
        self.normalize_stitches();
    }

    /// Move a page while preserving pairs whose pages remain adjacent.
    pub fn move_page(&mut self, from: usize, to: usize) -> bool {
        if from >= self.pages.len() || to >= self.pages.len() {
            return false;
        }
        let stitch_sources = self.stitch_sources();
        let page = self.pages.remove(from);
        self.pages.insert(to, page);
        self.restore_stitches_for_page_order(stitch_sources);
        true
    }

    /// Remove a page while preserving stitch pairs whose pages remain adjacent.
    pub fn remove_page(&mut self, index: usize) -> bool {
        if index >= self.pages.len() {
            return false;
        }
        let stitch_sources = self.stitch_sources();
        self.pages.remove(index);
        self.restore_stitches_for_page_order(stitch_sources);
        true
    }

    fn stitch_sources(&self) -> Vec<(String, String)> {
        let filenames = self
            .pages
            .iter()
            .map(|page| page.filename.clone())
            .collect::<Vec<_>>();
        self.stitch_sources_in_order(&filenames)
    }

    fn stitch_sources_in_order(&self, filenames: &[String]) -> Vec<(String, String)> {
        self.stitches
            .iter()
            .filter_map(|[first, second]| {
                Some((
                    filenames.get(first.checked_sub(1)?)?.clone(),
                    filenames.get(second.checked_sub(1)?)?.clone(),
                ))
            })
            .collect()
    }

    fn restore_stitches_for_page_order(&mut self, stitch_sources: Vec<(String, String)>) {
        self.stitches = stitch_sources
            .into_iter()
            .filter_map(|(first_source, second_source)| {
                let first = self
                    .pages
                    .iter()
                    .position(|page| page.filename == first_source)?;
                let second = self
                    .pages
                    .iter()
                    .position(|page| page.filename == second_source)?;
                (second == first + 1).then_some([first + 1, second + 1])
            })
            .collect();
        self.normalize_stitches();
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
        let mut old_page_order = self
            .pages
            .iter()
            .map(|page| page.filename.clone())
            .collect::<Vec<_>>();
        for filename in filenames {
            if !old_page_order.contains(filename) {
                old_page_order.push(filename.clone());
            }
        }
        self.migrate_legacy_stitches(&old_page_order);
        let stitch_sources = self.stitch_sources_in_order(&old_page_order);
        let ordered_filenames = self.order_filenames(filenames.to_vec());
        let filenames_set: std::collections::HashSet<&str> =
            filenames.iter().map(String::as_str).collect();
        self.pages
            .retain(|page| filenames_set.contains(page.filename.as_str()));

        for filename in &ordered_filenames {
            if !self.pages.iter().any(|page| page.filename == *filename) {
                self.pages.push(PageMetadata {
                    filename: filename.clone(),
                    ..PageMetadata::default()
                });
            }
        }
        self.restore_stitches_for_page_order(stitch_sources);
    }

    /// Load a manifest and migrate legacy fields to the current format.
    pub fn upgrade_to_current(toml_str: &str) -> Result<Manifest, toml::de::Error> {
        let mut manifest: Manifest = toml::from_str(toml_str)?;
        if manifest.version < Manifest::default_version() {
            manifest.version = Manifest::default_version();
        }
        if manifest.meta.comments.is_none() {
            manifest.meta.comments = None;
        }
        manifest.migrate_legacy_external_pages();
        Ok(manifest)
    }

    /// Compatibility wrapper for callers using the original migration method.
    pub fn upgrade_from_v0_to_v1(toml_str: &str) -> Result<Manifest, toml::de::Error> {
        Self::upgrade_to_current(toml_str)
    }
}

fn is_gif_page_source(source: &str) -> bool {
    source
        .split(['?', '#'])
        .next()
        .and_then(|path| std::path::Path::new(path).extension())
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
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
            stitches: Vec::new(),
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
        assert_eq!(manifest.version, Manifest::default_version());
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
                    ..PageMetadata::default()
                },
                PageMetadata {
                    filename: "first.png".into(),
                    ..PageMetadata::default()
                },
            ],
            stitches: vec![[1, 2]],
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
        assert_eq!(parsed.stitches, manifest.stitches);
        assert!(serialized.contains("stitches = [[1, 2]]"));
        assert!(!serialized.contains("stitch_with_next"));
    }

    #[test]
    fn legacy_stitches_migrate_and_manifest_version_is_upgraded() {
        let mut manifest: Manifest = toml::from_str(
            r#"
                version = 1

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

        manifest.migrate_legacy_stitches(&["page-1.jpg".into(), "page-2.jpg".into()]);

        assert_eq!(manifest.reading.unwrap().spread_mode, SpreadMode::Custom);
        assert_eq!(manifest.version, Manifest::default_version());
        assert_eq!(manifest.stitches, vec![[1, 2]]);
        assert!(!manifest.pages[0].stitch_with_next);
        let serialized = toml::to_string(&manifest).unwrap();
        assert!(serialized.contains("stitches = [[1, 2]]"));
        assert!(!serialized.contains("stitch_with_next"));

        let old_reading: ReadingSettings = toml::from_str("dual_page_mode = true").unwrap();
        assert_eq!(old_reading.spread_mode, SpreadMode::Aligned);
    }

    #[test]
    fn legacy_stitches_use_effective_order_when_manifest_pages_are_partial() {
        let mut manifest = Manifest::upgrade_to_current(
            r#"
                version = 1

                [meta]
                title = "Comic"
                author = "Author"

                [[pages]]
                source = "page-1.jpg"

                [[pages]]
                source = "page-2.jpg"
                stitch_with_next = true
            "#,
        )
        .unwrap();
        let filenames = (1..=4)
            .map(|page| format!("page-{page}.jpg"))
            .collect::<Vec<_>>();

        assert!(manifest.stitches.is_empty());
        manifest.migrate_legacy_stitches(&filenames);

        assert_eq!(manifest.stitches, vec![[2, 3]]);
        assert!(manifest.pages.iter().all(|page| !page.stitch_with_next));
    }

    #[test]
    fn page_reordering_preserves_stitches_for_adjacent_sources() {
        let mut manifest = Manifest {
            pages: (1..=4)
                .map(|page| PageMetadata {
                    filename: format!("page-{page}.jpg"),
                    ..PageMetadata::default()
                })
                .collect(),
            stitches: vec![[2, 3]],
            ..Manifest::default()
        };

        assert!(manifest.move_page(3, 0));
        assert_eq!(manifest.stitches, vec![[3, 4]]);

        assert!(manifest.move_page(2, 0));
        assert!(manifest.stitches.is_empty());
    }

    #[test]
    fn removing_page_preserves_remaining_adjacent_stitches() {
        let mut manifest = Manifest {
            pages: (1..=5)
                .map(|page| PageMetadata {
                    filename: format!("page{page}.png"),
                    ..PageMetadata::default()
                })
                .collect(),
            stitches: vec![[1, 2], [4, 5]],
            ..Manifest::default()
        };

        assert!(manifest.remove_page(2));
        assert_eq!(
            manifest
                .pages
                .iter()
                .map(|page| page.filename.as_str())
                .collect::<Vec<_>>(),
            vec!["page1.png", "page2.png", "page4.png", "page5.png"]
        );
        assert_eq!(manifest.stitches, vec![[1, 2], [3, 4]]);
        assert!(!manifest.remove_page(4));
    }

    #[test]
    fn set_stitch_adds_one_based_pairs_and_rejects_overlaps() {
        let mut manifest = Manifest {
            pages: (1..=4)
                .map(|page| PageMetadata {
                    filename: format!("page-{page}.jpg"),
                    ..PageMetadata::default()
                })
                .collect(),
            ..Manifest::default()
        };

        manifest.set_stitch(1, true).unwrap();
        assert_eq!(manifest.stitches, vec![[2, 3]]);
        assert!(manifest.has_stitch_start(1));
        assert!(!manifest.has_stitch_start(2));
        assert_eq!(
            manifest.set_stitch(2, true),
            Err("Stitch pairs cannot overlap.")
        );
        manifest.set_stitch(1, false).unwrap();
        assert!(manifest.stitches.is_empty());
        assert!(manifest.set_stitch(3, true).is_err());
    }

    #[test]
    fn synchronizing_page_removals_reindexes_remaining_stitches() {
        let mut manifest = Manifest {
            pages: (1..=4)
                .map(|page| PageMetadata {
                    filename: format!("page-{page}.jpg"),
                    ..PageMetadata::default()
                })
                .collect(),
            stitches: vec![[2, 3]],
            ..Manifest::default()
        };
        let filenames = vec![
            "page-2.jpg".into(),
            "page-3.jpg".into(),
            "page-4.jpg".into(),
        ];

        manifest.synchronize_pages(&filenames);

        assert_eq!(manifest.stitches, vec![[1, 2]]);
    }

    #[test]
    fn explicit_stitches_override_legacy_page_markers() {
        let manifest: Manifest = toml::from_str(
            r#"
                stitches = []

                [meta]
                title = "Comic"
                author = "Author"

                [[pages]]
                source = "page-1.jpg"
                stitch_with_next = true

                [[pages]]
                source = "page-2.jpg"
            "#,
        )
        .unwrap();

        assert!(manifest.stitches.is_empty());
        assert!(!manifest.pages[0].stitch_with_next);
    }

    #[test]
    fn legacy_page_filenames_and_external_urls_migrate_to_sources() {
        let manifest = Manifest::upgrade_to_current(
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
