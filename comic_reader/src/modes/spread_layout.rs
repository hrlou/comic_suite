use crate::prelude::{PageMetadata, SpreadAlignment};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CustomSpreadLayout {
    pair_starts: Vec<bool>,
}

impl CustomSpreadLayout {
    pub(crate) fn from_manifest(filenames: &[String], pages: &[PageMetadata]) -> Self {
        let marked_pages: HashSet<&str> = pages
            .iter()
            .filter(|page| page.stitch_with_next)
            .map(|page| page.filename.as_str())
            .collect();
        let mut pair_starts = vec![false; filenames.len()];
        let mut page = 0;
        while page + 1 < filenames.len() {
            if marked_pages.contains(filenames[page].as_str())
                && !is_gif_filename(&filenames[page])
                && !is_gif_filename(&filenames[page + 1])
            {
                pair_starts[page] = true;
                page += 2;
            } else {
                page += 1;
            }
        }

        Self { pair_starts }
    }

    pub(crate) fn from_alignment(filenames: &[String], alignment: SpreadAlignment) -> Self {
        let mut pair_starts = vec![false; filenames.len()];
        for page in 0..filenames.len().saturating_sub(1) {
            if alignment.is_spread_start(page)
                && !is_gif_filename(&filenames[page])
                && !is_gif_filename(&filenames[page + 1])
            {
                pair_starts[page] = true;
            }
        }

        Self { pair_starts }
    }

    pub(crate) fn has_pair_start(&self, page: usize) -> bool {
        self.pair_starts.get(page).copied().unwrap_or(false)
    }

    pub(crate) fn second_page(&self, page: usize) -> Option<usize> {
        self.has_pair_start(page).then(|| page + 1)
    }

    pub(crate) fn spread_start(&self, page: usize) -> usize {
        if page > 0 && self.has_pair_start(page - 1) {
            page - 1
        } else {
            page
        }
    }

    pub(crate) fn spread_count(&self) -> usize {
        let mut count = 0;
        let mut page = 0;
        while page < self.pair_starts.len() {
            page += if self.has_pair_start(page) { 2 } else { 1 };
            count += 1;
        }
        count
    }

    pub(crate) fn page_at_spread(&self, spread: usize) -> usize {
        let mut page = 0;
        for _ in 0..spread {
            if page >= self.pair_starts.len() {
                return self.pair_starts.len();
            }
            page += if self.has_pair_start(page) { 2 } else { 1 };
        }
        page
    }

    pub(crate) fn spread_index(&self, page: usize) -> usize {
        let target = self.spread_start(page);
        let mut spread = 0;
        let mut current = 0;
        while current < target {
            current += if self.has_pair_start(current) { 2 } else { 1 };
            spread += 1;
        }
        spread
    }
}

pub(crate) fn is_gif_filename(filename: &str) -> bool {
    filename
        .split(['?', '#'])
        .next()
        .and_then(|path| std::path::Path::new(path).extension())
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

#[cfg(test)]
mod tests {
    use super::{CustomSpreadLayout, is_gif_filename};
    use crate::prelude::PageMetadata;
    use crate::prelude::SpreadAlignment;

    #[test]
    fn custom_spreads_only_pair_marked_adjacent_pages() {
        let filenames = (1..=6)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let pages = vec![
            PageMetadata {
                filename: "2.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
            PageMetadata {
                filename: "5.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
        ];
        let layout = CustomSpreadLayout::from_manifest(&filenames, &pages);

        assert_eq!(layout.spread_count(), 4);
        assert_eq!(layout.page_at_spread(0), 0);
        assert_eq!(layout.page_at_spread(1), 1);
        assert_eq!(layout.second_page(1), Some(2));
        assert_eq!(layout.page_at_spread(2), 3);
        assert_eq!(layout.second_page(4), Some(5));
        assert_eq!(layout.spread_index(2), 1);
        assert_eq!(layout.spread_start(2), 1);
    }

    #[test]
    fn custom_spread_count_matches_single_and_paired_pages() {
        let filenames = (1..=7)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let pages = vec![
            PageMetadata {
                filename: "2.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
            PageMetadata {
                filename: "6.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
        ];
        let layout = CustomSpreadLayout::from_manifest(&filenames, &pages);

        assert_eq!(layout.spread_count(), 5);
        assert_eq!(
            (0..layout.spread_count())
                .map(|spread| layout.page_at_spread(spread))
                .collect::<Vec<_>>(),
            vec![0, 1, 3, 4, 5]
        );
    }

    #[test]
    fn custom_spreads_ignore_orphaned_and_overlapping_markers() {
        let filenames = (1..=3)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let pages = vec![
            PageMetadata {
                filename: "1.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
            PageMetadata {
                filename: "2.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
            PageMetadata {
                filename: "3.jpg".into(),
                stitch_with_next: true,
                ..PageMetadata::default()
            },
        ];
        let layout = CustomSpreadLayout::from_manifest(&filenames, &pages);

        assert_eq!(layout.spread_count(), 2);
        assert_eq!(layout.second_page(0), Some(1));
        assert_eq!(layout.second_page(1), None);
        assert_eq!(layout.second_page(2), None);
    }

    #[test]
    fn gif_pages_are_not_included_in_custom_or_aligned_spreads() {
        let filenames = vec![
            "1.jpg".into(),
            "2.gif".into(),
            "3.jpg".into(),
            "4.jpg".into(),
        ];
        let pages = vec![PageMetadata {
            filename: "3.jpg".into(),
            stitch_with_next: true,
            ..PageMetadata::default()
        }];
        let custom = CustomSpreadLayout::from_manifest(&filenames, &pages);
        let aligned = CustomSpreadLayout::from_alignment(&filenames, SpreadAlignment::Pages1And2);

        assert_eq!(custom.second_page(2), Some(3));
        assert_eq!(custom.second_page(0), None);
        assert_eq!(aligned.second_page(0), None);
        assert!(is_gif_filename("https://example.com/page.GIF?x=1"));
    }
}
