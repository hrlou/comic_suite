# Plugins

Comic Suite plugins are installed per user and are discovered from:

```text
%APPDATA%\Roaming\comic-suite\Comic Suite\plugins
```

Each plugin lives in its own directory:

```text
plugins/
  google_images/
	plugin.toml
	plugin.lua
	icon.png       # optional
```

The metadata file uses this format:

```toml
[plugin]
name = "Google Images"
version = "0.1.0"
entry_point = "plugin.lua"
icon = "icon.png"
homepage = "https://images.google.com/"
```

Entry points and icons must stay inside the plugin directory. The reader validates
the metadata and refuses missing or unsafe paths.

## Search contract

The planned Lua host will expose network access through a restricted host API.
Plugins will not receive arbitrary filesystem or process access. A plugin search
function returns normalized image or comic records:

```lua
function search(query)
	local html = http_get("https://example.test/search?q=" .. html_escape(query))
	local results = {}

	for title, image_url, comic_url in extract_results(html) do
		table.insert(results, {
			title = title,
			image_url = image_url,
			comic_url = comic_url,
			kind = "image", -- "image" or "comic"
		})
	end

	return { results = results }
end
```

For a multi-page comic, include a `pages` array. The first page may also be
used as `image_url` for previews:

```lua
table.insert(results, {
	title = "Flags",
	image_url = pages[1],
	pages = pages,
	kind = "comic",
})
```

The host will display each plugin on the Home screen with its name, version,
and optional icon. Selecting a plugin will open its search view. Search results
can represent single images or complete webcomics.

## Bookmarks

Bookmarked plugin results will be copied or downloaded into an application-owned
directory under:

```text
%APPDATA%\Roaming\comic-suite\Comic Suite\plugin-bookmarks\<plugin-name>
```

The saved item will retain its source URL and plugin name so it can be refreshed
or opened again later. Plugin bookmarks will not silently overwrite ordinary
reader bookmarks.

## Example

See [docs/examples/plugins/google_images](examples/plugins/google_images) for a
Google Images plugin example. It demonstrates the search result contract, but
the Lua runtime and Home-screen search view are still being implemented.

