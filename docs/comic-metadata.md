# Comic Metadata Standard

Comic Suite optionally reads a `manifest.toml` from the root of a comic
archive or image folder. CBZ files without a manifest remain supported; their
image entries are read in the backend's normal order.

The manifest describes comic metadata, reading preferences, and the ordered
pages. Every page can use a local archive path or a direct HTTP(S) image URL.
See the [example manifest](example-manifest.toml).

## Manifest structure

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `version` | integer | No | Manifest format version; defaults to `1`. |
| `[meta]` | table | Yes | Comic identity and descriptive metadata. |
| `[reading]` | table | No | Per-comic reading preferences. |
| `[[pages]]` | array of tables | No | Pages in reading order. |

## Comic metadata: `[meta]`

| Field | TOML type | Required | Default / meaning |
| --- | --- | --- | --- |
| `title` | string | Yes | Comic title. |
| `author` | string | Yes | Comic creator or author. |
| `series` | string | No | Series name; defaults to an empty string. |
| `publisher` | string | No | Publisher or imprint; defaults to an empty string. |
| `volume` | integer | No | Volume number; omitted when unknown. |
| `issue` | string | No | Issue number or identifier; defaults to an empty string. |
| `year` | integer | No | Publication year; omitted when unknown. |
| `language` | string | No | Language code or description; defaults to an empty string. |
| `description` | string | No | Synopsis; defaults to an empty string. |
| `genres` | array of strings | No | Genre labels; defaults to an empty array. |
| `tags` | array of strings | No | User-defined comic tags; defaults to an empty array. |
| `comments` | array of strings | No | Optional comments retained in the metadata model. |

## Reading preferences: `[reading]`

| Field | TOML type | Required | Default / meaning |
| --- | --- | --- | --- |
| `dual_page_mode` | boolean | No | Whether to show paired pages; defaults to `false`. |
| `spread_mode` | string | No | `"aligned"` pairs pages according to `spread_alignment`; `"custom"` pairs only pages marked with `stitch_with_next`. Defaults to `"aligned"`. |
| `spread_alignment` | string | No | `"1-2"` pairs pages 1–2, 3–4, etc. `"2-3"` leaves page 1 alone, then pairs 2–3, 4–5, etc. Defaults to `"1-2"`. |
| `right_to_left` | boolean | No | Optional reading-direction override. `true` means right-to-left, `false` means left-to-right, and omission uses the reader's saved preference. |

`right_to_left` is an optional boolean, not a required true/false setting:
omitting it is distinct from explicitly setting it to `false`.

For custom spreads, set `spread_mode = "custom"` and mark the first page of
each pair with `stitch_with_next = true`. Pairs are adjacent and may not
overlap; if the next page is also marked, the earlier pair takes precedence.
The markers apply when dual-page mode is enabled.

## Pages: `[[pages]]`

Each page entry describes one page in reading order:

| Field | TOML type | Required | Default / meaning |
| --- | --- | --- | --- |
| `source` | string | Yes | Archive-relative local image path or direct HTTP(S) image URL. |
| `title` | string | No | Page title; defaults to an empty string. |
| `note` | string | No | Page note or caption; defaults to an empty string. |
| `tags` | array of strings | No | Page-specific tags; defaults to an empty array. |
| `stitch_with_next` | boolean | No | In custom spread mode, pair this page with the next page; defaults to `false`. |
| `store_locally` | boolean | No | For URL sources, keep a downloaded image snapshot inside the comic; defaults to `false`. |

The `source` value for a URL must identify an image directly. Comic Suite does
not scrape HTML pages. URLs are fetched as needed and cached in memory for the
current reader session. When `store_locally = true`, the image snapshot is
stored in the comic and reused until refreshed. Folder and CBZ/ZIP comics also
persist generated remote-page thumbnails. These internal assets are kept in
`._pages/` and `._thumbs/` and are not listed as comic pages. RAR and 7z
backends do not support embedded page assets, so remote pages use session
caching there.

Example page entries:

```toml
[[pages]]
source = "images/001-cover.jpg"
title = "Cover"

[[pages]]
source = "https://example.org/comic/page-002.jpg"
store_locally = true
```

The order of `[[pages]]` entries defines reading order. Image entries that are
not listed are appended after the manifest pages in the backend's normal
order. Use the exact path as it appears in the archive or folder.

## Compatibility and editing

Manifests without a `version` are interpreted as version `1`; version `0`
manifests are upgraded when loaded. The former page key `filename` is accepted
as an alias for `source`. Legacy manifests using `[external_pages]` with a
`urls` array are migrated to URL-backed page entries; the archive-wide
`web_archive` flag is no longer needed.

Use **Tools → Edit Comic** in the reader to add local pages, download an image
from a URL into the comic, add a URL-backed page, manage local snapshots, and
edit metadata and page order.

Folders and CBZ/ZIP archives support the full editor, including page sources,
page order, per-page metadata, and embedded snapshots. RAR and 7z archives
support comic details and reading preferences; page-level editing is
read-only. Use **Convert to CBZ** in the editor to create an editable CBZ copy.
The converted file replaces the old path in recent comics and bookmarks.
Preferences can be set to delete the original only after conversion and path
updates succeed.
