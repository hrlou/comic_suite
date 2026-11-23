# Comic Suite

Comic Suite is a modular, cross-platform comic archive toolkit and reader. It provides a fast, modern comic book reader (`comic_reader`), a thumbnail generator CLI (`comic_thumbgen`), and a reusable Rust library (`comic_archive`) for working with comic book archives (CBZ, CBR, and web-based comics).

---

## Features

- **Read CBZ (ZIP), CBR (RAR), and web-based comic archives**
- **Browse folders from an editable path bar, open image folders as comics, and see cover thumbnails for supported archives**
- **Fast, responsive UI with pan/zoom and dual/single page modes**
- **Manifest support for metadata and web archives**
- **Thumbnail generation CLI for integration with file managers**
- **Modular Rust library for archive handling, usable in other projects**
- **Cross-platform: Windows and Linux support**

---

## Project Structure

- **comic_reader**: The main GUI comic book reader application (eframe/egui-based).
- **comic_thumbgen**: A CLI tool to generate JPEG thumbnails from comic archives.
- **comic_archive**: A Rust library crate providing archive reading, manifest, and thumbnail logic.

---

## Building and Installing

### Prerequisites

- **Rust toolchain** (https://rustup.rs)
- **Cargo** (comes with Rust)
- **Git** (to clone the repository)

#### For CBR/RAR support:
- **Windows**: [WinRAR](https://www.win-rar.com/) or [UnRAR](https://www.rarlab.com/rar_add.htm) must be installed and available in your `PATH`.
- **Linux**: Install `unrar` via your package manager (`sudo apt install unrar` or equivalent).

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

Cargo places the executables in `%USERPROFILE%\.cargo\bin`. Make sure this directory is on your `PATH` to run `comic_reader` or `comic_thumbgen` from PowerShell. A Rust toolchain is required.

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
   cargo run -p comic_thumbgen --release -- <archive.cbz|archive.cbr> <output.jpg>
   ```

5. **(Optional) Build an installer:**
   - Install [Inno Setup](https://jrsoftware.org/isinfo.php).
   - Run the installer generator (see workspace documentation).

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
   cargo run -p comic_thumbgen --release -- <archive.cbz|archive.cbr> <output.jpg>
   ```

---

## Usage

- **comic_reader**: Open comics or use **View → Browse Folders** to navigate directories, open folders as image comics, and browse supported archive thumbnails.
- **comic_thumbgen**: Generate a JPEG thumbnail for a comic archive (for file manager integration or scripts).
- **comic_archive**: Use as a Rust library in your own projects to read, write, and process comic archives.

---

## CBW: Comic Book Web File

Comic Suite supports "web archives"—CBZ files that reference images on the internet via a manifest.
Downloaded pages are cached in a temporary directory under the operating system's standard
application cache location and removed when the archive is closed.

```
webcomic.web.cbz
├── manifest.toml   # TOML manifest
└── thumb.jpg    	# optional: thumbnail
```

Example manifest:
```toml
# Example CBW (Comic Book Web) Manifest
# Reference a comic from the internet

[reading]
dual_page_mode = true
spread_alignment = "2-3" # Use page 1 alone, then display pages 2-3, 4-5, ...
right_to_left = true

[meta]
title = "Foxes"
author = "Google Images"
web_archive = true

[external_pages]
urls = [
    "https://upload.wikimedia.org/wikipedia/commons/3/30/Vulpes_vulpes_ssp_fulvus.jpg",
    "https://i.natgeofe.com/k/6496b566-0510-4e92-84e8-7a0cf04aa505/red-fox-portrait_3x4.jpg",
    "https://maymont.org/wp-content/uploads/2020/04/banner-red-fox.jpg",
    "https://naturecanada.ca/wp-content/uploads/2022/01/January-2022-3.png",
    "https://friendsofanimals.org/wp-content/uploads/2023/12/foxfb.png",
]
```

The optional `[reading]` section stores preferences for that comic. Set
`spread_alignment` to `"1-2"` to pair pages 1-2, 3-4, and so on, or `"2-3"` to
leave page 1 alone and pair pages 2-3, 4-5, and so on. Dual-page mode defaults
to off when the `[reading]` section is absent; the reading direction uses the
application setting unless overridden in the manifest.

Use **Tools → Edit Comic** to open the full-screen editor. It supports
comic details (series, issue, publisher, volume, year, language, description,
genres, and tags), per-comic reading preferences, page notes and tags, and
drag-and-drop page ordering. Page order and notes are stored in the optional
`[[pages]]` manifest entries, keyed by each archive-relative `filename`.
Changes are staged until **Save Changes** is clicked.

---

## License

This project is licensed under the BSD 3-Clause License.  
See [LICENSE.md](LICENSE.md) for details.


---

## Contributing

Contributions, bug reports, and feature requests are welcome!  
Please open an issue or pull request on GitHub.

---

## Credits

- Built with [Rust](https://www.rust-lang.org/), [eframe/egui](https://github.com/emilk/egui), and [image](https://github.com/image-rs/image).
- RAR/CBR support via external tools (`unrar`, `rar`, `WinRAR`).

---

**Enjoy your comics!**
