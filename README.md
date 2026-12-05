# Comic Suite

Comic Suite is a modular, cross-platform comic archive toolkit and reader. It provides a fast, modern comic book reader (`comic_reader`), command-line tools (`comic_thumbgen` and `comic_editor`), and a reusable Rust library (`comic_archive`) for working with comic archives (CBZ, CBR, and CB7) and comics containing URL-backed pages.

---

## Features

- **Read CBZ (ZIP) and CBR (RAR) archives, including comics with URL-backed pages**
- **Browse folders from an editable path bar, open image folders as comics, and see cover thumbnails for supported archives**
- **Fast, responsive UI with pan/zoom and dual/single page modes**
- **Customizable reader appearance, including interface colors and selection highlights**
- **Manifest support for metadata, per-page sources, and reading preferences**
- **Thumbnail generation CLI for integration with file managers**
- **Scriptable comic creation and editing CLI**
- **Modular Rust library for archive handling, usable in other projects**
- **Cross-platform: Windows and Linux support**

---

In the reader's Settings, choose **Custom** under Appearance to edit interface
colors. Start from the light or dark preset and open **Custom theme colors**
to adjust them. **Selection and bookmark highlight** is available for every
appearance; **Automatic** restores the appearance's default. Changes are saved
automatically. Page overlays and diagnostic colors remain unchanged.

In the toolbar's **Image adjustments** dropdown, enable automatic color correction
(contrast stretching with a modest contrast and saturation boost), invert colors,
or adjust brightness, contrast, saturation, gamma, white balance (cool to warm),
and sharpening. Reset restores the neutral defaults. Settings are saved for the
reader, not per comic. They affect the reading view, including both pages of a
spread, without changing source files, comic exports, or thumbnails. **Save
Current Page** includes the active adjustments; adjusted still pages are saved
as PNG, and each page of a saved spread is adjusted separately. GIF images and
animated images are left unchanged by adjustments. Automatic correction is applied first,
followed by white balance, brightness, contrast, gamma, saturation, sharpening,
and finally inversion.

The **Tools** menu provides a session **Message Log** with the most recent
1,000 reader and archive info, warning, and error messages. **Diagnostics**
shows memory and network usage, decoded-page and thumbnail cache entries, and
web-cache statistics. It can inspect and clear saved cover thumbnails and clear
the current comic's decoded, page-thumbnail, and web caches. Visible pages and
in-flight downloads can refill caches after clearing.

---

## Project Structure

- **comic_reader**: The main GUI comic book reader application (eframe/egui-based).
- **comic_thumbgen**: A CLI tool to generate JPEG thumbnails from comic archives.
- **comic_explorer_thumbnail**: An experimental Windows Explorer CBZ and CB7 thumbnail provider.
- **comic_archive**: A Rust library crate providing archive reading, manifest, and thumbnail logic.
- **comic_editor**: A script-friendly CLI for creating, inspecting, editing, and converting comics.

---

## Building and Installing

### Prerequisites

- **Rust toolchain** (https://rustup.rs), version 1.95 or newer for the reader
  and full workspace. The workspace uses the Rust 2024 edition.
- **Cargo** (comes with Rust)
- **Git** (to clone the repository)

#### For CBR/RAR support:
- **Windows**: [WinRAR](https://www.win-rar.com/) or [UnRAR](https://www.rarlab.com/rar_add.htm) must be installed and available in your `PATH`.
- **Linux**: Install `unrar` via your package manager (`sudo apt install unrar` or equivalent).

For CB7/7z archive support in `comic_thumbgen`, install 7-Zip. The `7z` command
must be on your `PATH` unless 7-Zip is installed in a standard Windows
Program Files directory.

---

### Windows

To install the application directly from GitHub using PowerShell:

```powershell
cargo install --git https://github.com/hrlou/comic_suite.git --locked comic_reader
```

Optionally install the thumbnail generator too:

```powershell
cargo install --git https://github.com/hrlou/comic_suite.git --locked comic_thumbgen
```

Install the comic editing CLI:

```powershell
cargo install --git https://github.com/hrlou/comic_suite.git --locked --package comic_editor
```

Cargo places the executables in `%USERPROFILE%\.cargo\bin`. Make sure this directory is on your `PATH` to run `comic_reader`, `comic_thumbgen`, or `comic_editor` from PowerShell. A Rust toolchain is required.

1. **Clone the repository:**

   ```sh
   git clone https://github.com/hrlou/comic_suite.git
   cd comic_suite
   ```

2. **Build the project:**

   ```sh
   cargo build --release --all-features
   ```

3. **Run the comic reader:**

   ```sh
   cargo run -p comic_reader --release
   ```

4. **Generate a thumbnail:**

   ```sh
   cargo run -p comic_thumbgen --release -- <archive.cbz|archive.cbr|archive.cb7> <output.jpg>
   ```

5. **(Optional) Build an installer:**
   ```powershell
   cargo run -p comic_suite_packaging
   ```

   This builds the reader, thumbnail generator, editor, and Explorer thumbnail
   provider, then creates a setup executable in `target\installer`. On first
   use, cargo-packager downloads its NSIS toolchain. The current-user installer
   includes `README.md`, `LICENSE.md`, and `docs`, registers comic file
   associations and CBZ/CB7 thumbnails, and adds the install directory to PATH.
   Uninstall removes its thumbnail registration and any PATH entry it added.
   An existing directly registered CBZ or CB7 thumbnail provider is not replaced;
   the installer reports a warning instead. The installer is unsigned unless
   signed separately.

   **Experimental:** Installation and uninstallation have not been tested
   end to end. The cargo-packager file-association command does not
   quote the executable path and its uninstall template does not remove those
   associations. Do not rely on this installer until these issues are fixed.

### Experimental Explorer thumbnails

The separate Windows shell extension displays a CBZ or CB7's first local image in
Explorer, using manifest page order when available. It does not currently
support CBR or URL-backed pages. The extension reads the archive through
Explorer's stream interface and does not launch `comic_thumbgen` or require
7-Zip to be installed. Large solid CB7 archives may take longer to thumbnail;
the provider limits the amount it decompresses to protect Explorer.

Build it for the same architecture as Windows Explorer (normally x64):

```powershell
cargo build --release -p comic_explorer_thumbnail
```

To register the resulting DLL for the current user, run:

```powershell
.\comic_explorer_thumbnail\register.ps1
```

The installer registers the provider automatically; `cargo install` does
not. For manual registration, the script refuses to replace an existing
directly registered CBZ or CB7 thumbnail provider or a Comic Suite provider registered
from another location.
The DLL must remain at its registered path; use `-DllPath <absolute-path>` if
you have placed it elsewhere. To unregister it:

```powershell
.\comic_explorer_thumbnail\register.ps1 -Unregister
```

Explorer caches thumbnails, so previously cached results may remain until
the cache is refreshed. These commands do not change the default program for
opening comic files. The provider is experimental and unsigned; verify it with
your own archives before relying on it.

---

### Linux

1. **Clone the repository:**

   ```sh
   git clone https://github.com/hrlou/comic_suite.git
   cd comic_suite
   ```

2. **Install dependencies:**

   ```sh
   sudo apt install libgtk-3-dev unrar
   ```

3. **Build the project:**

   ```sh
   cargo build --release --all-features
   ```

4. **Run the comic reader:**

   ```sh
   cargo run -p comic_reader --release
   ```

5. **Generate a thumbnail:**

   ```sh
   cargo run -p comic_thumbgen --release -- <archive.cbz|archive.cbr|archive.cb7> <output.jpg>
   ```

---

## Usage

- **comic_reader**: Open comics or use **View → Browse Folders** to navigate directories, open folders as image comics, and browse supported archive thumbnails.
- **comic_thumbgen**: Generate a JPEG thumbnail for a comic archive (for file manager integration or scripts).
- **comic_archive**: Use as a Rust library in your own projects to read, write, and process comic archives.
- **comic_editor**: Create and modify comics from scripts using explicit subcommands. Run `comic_editor --help` for the full, colorized command reference.

---

## Comic metadata and URL-backed pages

Comic Suite reads a `manifest.toml` at the root of a comic archive or image
folder; CBZ files without a manifest continue to work. A page source can be a
local image path or a direct HTTP(S) image URL. The manifest format, URL page
behavior, compatibility, and supported fields are documented in the
[Comic Metadata Standard](docs/comic-metadata.md), with a complete
[example manifest](docs/example-manifest.toml).

Use **Tools → Edit Comic** in the reader to add local pages, download images
from URLs, add URL-backed pages, manage local snapshots, and edit metadata,
reading preferences, page notes and tags, and page order. Changes are staged
until **Save Changes** or the configured **Save** shortcut (Ctrl+S by default)
is used. Select a page and press Enter (or the
configured **Open selected item** shortcut) to inspect it. Stitched pages are
shown together; newly added pages must be saved before inspection.
Page previews load in the background, with a spinner on each loading page.
The thumbnail grid also loads previews in the background; a failed preview is
marked unavailable and retried after a short delay.
Press Enter to confirm page deletion or CBZ conversion; deleting a page remains
staged until you save the editor's changes. After deleting a page, the editor
selects the previous page when available, or the next page if the first was
deleted.
New local pages share one numbering sequence across image formats, using names
such as `page_0001.jpg` and `page_0002.gif`. Select a local page to rename its
filename; renames are staged until saved and keep the original extension.
URL-backed pages retain their URLs.

RAR and 7z editing is limited to comic details and reading preferences. The
editor offers conversion to CBZ for page-level controls; the converted CBZ
replaces the original path in recent comics and bookmarks. Original-file
deletion after successful conversion is optional in Settings.

Open Settings with the cog in the top-right toolbar. Under **Controls**, select
a shortcut and press a new key combination; changes are saved automatically.
Under **Reading**, adjust **Wheel zoom sensitivity** to control image-view
scroll-wheel zoom speed. Under **Performance**, control how many local or remote
pages are preloaded; zero disables reading ahead. **Data** contains cache and
history clearing and preference reset. Reset preserves bookmarks, recent comics,
and the last folder.
In image view, use **+ / -** to zoom, hold **W / A / S / D** to move around
the image, and press Space to fit and center it. These shortcuts can be
reassigned independently under **Controls**. Space in the thumbnail grid still
returns to image view by default. Existing custom shortcuts are preserved; new
shortcuts use an available alternative if their default is already assigned.
Use **Tools → Bookmark Comic** to bookmark the open comic; it will appear under
**Bookmarks** on the home screen.
To use H/J/K/L for navigation, reassign the directional shortcuts; first
reassign any conflicting shortcuts. The defaults are H for Home, F for folder
browsing, J for image view, G for the comic editor, K for the thumbnail grid,
and semicolon for dual-page layout. Ctrl+S saves editor changes in the editor
and opens the current-page export dialog in image view or the thumbnail grid.
It does nothing in Home, folder browsing, or Settings. Existing saved bindings
are preserved. The previous default editor shortcut D moves to G when available;
if G is in use, D is retained and pan right gets another available key. Use
**Reset Controls** in Settings to adopt all new defaults.
In image view, the bottom bar groups page navigation, page jump, and zoom
controls, including plus and minus buttons. The thumbnail grid uses its own
independently configurable zoom shortcuts.
The top toolbar has a single image/grid toggle and an adjacent comic editor
button. The toggle is highlighted in image and grid modes; from another screen it returns
to the last image or grid view rather than switching views.

Use **File → Export Comic** (Ctrl+Shift+S) to export a CBZ using the current
spread settings. **File → Move Comic** (Ctrl+Shift+M) moves the original archive
to a selected folder and reloads it, retaining its current page, bookmarks,
and recent-history references. Move is disabled for image folders, while a comic
is being exported or loaded, and when the editor has unsaved changes. An
existing destination file is never overwritten. Both shortcuts are remappable.
By default, opening Home or the folder browser unloads the current comic.
Disable this under **Settings > Performance** to keep it loaded. Unsaved editor
changes must be saved or discarded before unloading.

For example, scripts can create a CBZ and set metadata with:

```powershell
comic_editor create .\issue.cbz
comic_editor set .\issue.cbz --title "Issue One" --author "Example Artist" --direction rtl
comic_editor page add-local .\issue.cbz .\cover.jpg .\page-001.jpg
```

---

## License

This project is licensed under the BSD 3-Clause License.  
See [LICENSE.md](LICENSE.md) for details.


---

## Contributing

Contributions, bug reports, and feature requests are welcome!  
Please open an issue or pull request on GitHub.

---

## TODO

 - Command line tool for creating and modifying comics, which can be used by external programs to generate compliant comics
---

## Credits

- Built with [Rust](https://www.rust-lang.org/), [eframe/egui](https://github.com/emilk/egui), and [image](https://github.com/image-rs/image).
- RAR/CBR support via external tools (`unrar`, `rar`, `WinRAR`).

---

**Enjoy your comics!**
