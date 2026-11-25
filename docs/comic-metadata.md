# Comic Metadata Standard

Comic Suite stores comic metadata in a TOML file named `manifest.toml` at the
root of an archive or image folder. For ZIP/CBZ archives, the manifest is a
root-level archive entry. The same format is used for local comics and web
comics.

See the [example manifest](example-manifest.toml) for a complete local-comic
example.

## Manifest structure

The top-level keys are:

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `version` | integer | No | Manifest format version. Defaults to `1`. |
| `[meta]` | table | Yes | Comic identity and descriptive metadata. |
| `[reading]` | table | No | Per-comic reading preferences. |
| `[[pages]]` | array of tables | No | Page order and page-specific details. |
| `[external_pages]` | table | For web comics | URLs for externally hosted comic pages. |

Fields marked optional may be omitted. A local comic needs a `[meta]` table;
`version` defaults to `1`, and `[reading]`, `[[pages]]`, and
`[external_pages]` are optional.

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
| `web_archive` | boolean | Yes | Set to `true` when the comic pages are external URLs. |
| `comments` | array of strings | No | Optional comments list retained in the metadata model. |

`title`, `author`, and `web_archive` should be provided in a TOML manifest.
For local archives and folders, set `web_archive = false`.

## Reading preferences: `[reading]`

| Field | TOML type | Required | Default / meaning |
| --- | --- | --- | --- |
| `dual_page_mode` | boolean | No | Whether to show two matching pages together; defaults to `false`. |
| `spread_mode` | string | No | `"aligned"` uses the selected alignment; `"custom"` pairs only pages marked with `stitch_with_next`. Defaults to `"aligned"`. |
| `spread_alignment` | string | No | `"1-2"` pairs pages 1–2, 3–4, etc. `"2-3"` leaves page 1 alone, then pairs 2–3, 4–5, etc. Defaults to `"1-2"`. |
| `right_to_left` | boolean | No | Per-comic direction override. Omit to use the reader's persisted application preference; `true` means right-to-left and `false` means left-to-right. |

`right_to_left` is intentionally optional: an omitted value is different from
`false`. This lets a manifest explicitly request left-to-right reading while
also allowing a comic to inherit the reader's configured default.

The existing aligned layouts remain available in `spread_mode = "aligned"`.
For explicit page pairs, set `spread_mode = "custom"` and mark the first page
of each pair with `stitch_with_next = true`. Pairs are adjacent and may not
overlap; if the next page is also marked, the earlier pair takes precedence.
These markers are ignored unless dual-page mode and custom spread mode are both
enabled.

```toml
[reading]
dual_page_mode = true
spread_mode = "custom"

[[pages]]
filename = "001-cover.jpg"

[[pages]]
filename = "002-left.jpg"
stitch_with_next = true

[[pages]]
filename = "003-right.jpg"

[[pages]]
filename = "004-full-page.jpg"
```

## Page order and details: `[[pages]]`

Each `[[pages]]` table describes one archive-relative image:

| Field | TOML type | Meaning |
| --- | --- | --- |
| `filename` | string | Image filename/path as it appears in the archive or folder. |
| `title` | string | Optional page title. |
| `note` | string | Optional page note or caption. |
| `tags` | array of strings | Optional page-specific tags. |
| `stitch_with_next` | boolean | Optional; when true in custom spread mode, pair this page with the next page in reading order. Defaults to `false`. |

The order of `[[pages]]` entries defines the order of matching pages. Images
not listed in the manifest are appended after the listed pages, in the
backend's normal order. Use the exact archive-relative filename; for web
comics, the filename is the corresponding page URL.

## Web comics: `[external_pages]`

For pages hosted online, set `meta.web_archive = true` and provide an
`[external_pages]` table containing `urls`, an array of image URLs in reading
order. The archive or folder must still contain the `manifest.toml`. Downloaded
pages are cached for the lifetime of the opened web comic.

```toml
[meta]
title = "Sample Web Comic"
author = "Example Creator"
web_archive = true

[external_pages]
urls = [
    "https://example.org/comic/page-001.jpg",
    "https://example.org/comic/page-002.jpg",
]
```

## Compatibility and editing

Manifests without a `version` are interpreted as version `1`; version `0`
manifests are upgraded to version `1` when loaded. The reader's **Tools → Edit
Comic** screen edits these fields and saves changes back to the manifest.
