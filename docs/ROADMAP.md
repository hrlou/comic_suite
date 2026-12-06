# Comic Suite Roadmap

## v0.2.3

The focus for v0.2.3 is reliability, discoverability, and release quality.

### Reliability and concurrency

- Continue replacing production `lock().unwrap()` calls where recovery is meaningful.
- Audit asynchronous page loading for duplicate requests and stale background tasks.
- Improve errors from poisoned locks and failed background tasks so they are useful to end users.
- Add tests for concurrent page loading, cache access, and recovery after worker failures.

Primary areas:

- `comic_reader/src/cache/`
- `comic_reader/src/app/export.rs`
- `comic_archive/src/web_archive.rs`

### Archive dependencies and errors

- Detect missing `unrar` and `7z` tools before opening an archive.
- Show which paths were searched and how to install the missing dependency.
- Report unsupported or corrupted archives with actionable error messages.
- Add tests for missing tools, corrupt archives, and failed extraction.

### Packaging and installation

- Test install, upgrade, uninstall, and file associations on clean Windows systems.
- Fix file-association quoting for paths containing spaces.
- Remove file associations during uninstall.
- Decide whether the Explorer thumbnail provider is stable enough to include by default.
- Add a repeatable release checklist for the installer.

### Reader and library experience

- Add a keyboard-shortcut help view showing all configurable bindings.
- Add retry controls for failed page loads and cover thumbnails.
- Add cancel buttons for long exports, conversions, and thumbnail generation.
- Show clearer progress for archive loading, network pages, exports, and moves.
- Improve missing-file handling with `Locate file` and `Remove entry` actions.
- Consider a library view with search, sorting, and recent/bookmark management.

### Editor improvements

- Move manifest validation off the UI thread.
- Validate missing pages and invalid metadata before saving.
- Make save and export operations transactional where possible.
- Improve large image-folder and large-manifest performance.
- Consider undo/redo for page ordering and metadata edits.

### Performance and caching

- Add an explicit size limit to the web cache, not only an entry-count limit.
- Make preload behavior responsive to local versus remote archives and available memory.
- Remove blocking calls from UI rendering paths.
- Show cache size, largest entries, and disk usage in Diagnostics.

### Testing and quality gates

- Run workspace tests on Windows and Linux.
- Add integration coverage for move, rename, conversion, recent paths, and bookmarks.
- Add configuration migration tests for older settings files.
- Add web-cache failure and retry tests.
- Add regression tests for installer and file-association behavior where practical.

## Milestones

### 0.2.3-alpha

- [x] Concurrency and lock-safety improvements.
- [x] Archive dependency diagnostics.
- [x] Configuration, cache, and path-management tests.
- [x] Specific error categories for poisoned resources, task failures, invalid state, and serialization.

Alpha validation completed with `cargo fmt --all -- --check` and
`cargo test --workspace --all-features`.

### 0.2.3-beta

- [ ] Retry, cancel, and progress improvements.
- [x] Missing-file recovery visibility and bookmark cleanup actions.
- [ ] Keyboard-shortcut help and accessibility polish.
- [ ] Web-cache failure and retry regression tests.
- [ ] Installer and file-association regression checks.

### 0.2.3-rc

- Installer and upgrade testing.
- Explorer thumbnail provider decision.
- Cross-platform CI and final regression pass.
