use crate::prelude::SpreadAlignment;
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CustomSpreadLayout {
    pair_starts: Arc<[bool]>,
    spread_pages: Arc<[usize]>,
}

impl CustomSpreadLayout {
    fn new(pair_starts: Vec<bool>) -> Self {
        let mut spread_pages = Vec::new();
        let mut page = 0;
        while page < pair_starts.len() {
            spread_pages.push(page);
            page += if pair_starts[page] { 2 } else { 1 };
        }
        Self {
            pair_starts: pair_starts.into(),
            spread_pages: spread_pages.into(),
        }
    }

    pub(crate) fn from_manifest(filenames: &[String], stitches: &[[usize; 2]]) -> Self {
        let requested_pair_starts = stitches
            .iter()
            .filter_map(|[first, second]| {
                (first.checked_add(1) == Some(*second) && *first > 0 && *second <= filenames.len())
                    .then_some(*first - 1)
            })
            .collect::<HashSet<_>>();
        let mut pair_starts = vec![false; filenames.len()];
        let mut page = 0;
        while page + 1 < filenames.len() {
            if requested_pair_starts.contains(&page)
                && !is_gif_filename(&filenames[page])
                && !is_gif_filename(&filenames[page + 1])
            {
                pair_starts[page] = true;
                page += 2;
            } else {
                page += 1;
            }
        }

        Self::new(pair_starts)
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

        Self::new(pair_starts)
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
        self.spread_pages.len()
    }

    pub(crate) fn page_at_spread(&self, spread: usize) -> usize {
        self.spread_pages
            .get(spread)
            .copied()
            .unwrap_or(self.pair_starts.len())
    }

    pub(crate) fn spread_index(&self, page: usize) -> usize {
        let target = self.spread_start(page);
        self.spread_pages.partition_point(|start| *start < target)
            + target.saturating_sub(self.pair_starts.len())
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
    use crate::prelude::SpreadAlignment;
    use std::sync::Arc;

    #[test]
    fn indexed_spread_lookups_match_sequential_layouts() {
        for len in 0usize..=8 {
            let filenames = (0..len)
                .map(|page| format!("{page}.jpg"))
                .collect::<Vec<_>>();
            for mask in 0..(1usize << len) {
                let stitches = (0..len.saturating_sub(1))
                    .filter(|page| mask & (1 << page) != 0)
                    .map(|page| [page + 1, page + 2])
                    .collect::<Vec<_>>();
                let layout = CustomSpreadLayout::from_manifest(&filenames, &stitches);
                let mut expected = Vec::new();
                let mut page = 0;
                while page < len {
                    expected.push(page);
                    page += if layout.has_pair_start(page) { 2 } else { 1 };
                }
                assert_eq!(layout.spread_count(), expected.len());
                for spread in 0..=len + 2 {
                    assert_eq!(
                        layout.page_at_spread(spread),
                        expected.get(spread).copied().unwrap_or(len)
                    );
                }
                for page in 0..=len + 2 {
                    let target = layout.spread_start(page);
                    let mut current = 0;
                    let mut spread = 0;
                    while current < target {
                        current += if layout.has_pair_start(current) { 2 } else { 1 };
                        spread += 1;
                    }
                    assert_eq!(layout.spread_index(page), spread);
                }
                let cloned = layout.clone();
                assert!(Arc::ptr_eq(&layout.pair_starts, &cloned.pair_starts));
                assert!(Arc::ptr_eq(&layout.spread_pages, &cloned.spread_pages));
            }
        }
    }

    #[test]
    fn custom_spreads_only_pair_marked_adjacent_pages() {
        let filenames = (1..=6)
            .map(|page| format!("{page}.jpg"))
            .collect::<Vec<_>>();
        let layout = CustomSpreadLayout::from_manifest(&filenames, &[[2, 3], [5, 6]]);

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
        let layout = CustomSpreadLayout::from_manifest(&filenames, &[[2, 3], [6, 7]]);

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
        let layout = CustomSpreadLayout::from_manifest(&filenames, &[[1, 2], [2, 3], [3, 4]]);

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
        let custom = CustomSpreadLayout::from_manifest(&filenames, &[[3, 4]]);
        let aligned = CustomSpreadLayout::from_alignment(&filenames, SpreadAlignment::Pages1And2);

        assert_eq!(custom.second_page(2), Some(3));
        assert_eq!(custom.second_page(0), None);
        assert_eq!(aligned.second_page(0), None);
        assert!(is_gif_filename("https://example.com/page.GIF?x=1"));
    }
}
