//! Compile-time helpers for archive format feature selection.

#[macro_export]
/// File extensions supported by the enabled archive features.
macro_rules! comic_exts {
    () => {{
        #[cfg(any(feature = "rar", feature = "7z"))]
        let mut v = vec!["cbz", "zip"];
        #[cfg(not(any(feature = "rar", feature = "7z")))]
        let v = vec!["cbz", "zip"];
        #[cfg(feature = "rar")]
        {
            v.push("cbr");
            v.push("rar");
        }
        #[cfg(feature = "7z")]
        {
            v.push("cb7");
            v.push("7z");
        }
        v
    }};
}

#[macro_export]
macro_rules! comic_filters {
    () => {{
        let mut dlg = rfd::FileDialog::new();
        let exts = $crate::comic_exts!();
        dlg = dlg.add_filter("Comic Book Archive", &exts);
        dlg = dlg.add_filter("Comic CBZ", &["cbz", "zip"]);
        #[cfg(feature = "rar")]
        {
            dlg = dlg.add_filter("Comic RAR", &["cbr", "rar"]);
        }
        #[cfg(feature = "7z")]
        {
            dlg = dlg.add_filter("Comic 7z", &["cb7", "7z"]);
        }
        dlg
    }};
}
