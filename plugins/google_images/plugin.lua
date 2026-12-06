-- Comic Suite plugin contract example.
-- The host provides http_get(url), which returns response text, and
-- html_escape(value) for safe query construction. Network access is supplied
-- by the host so plugins do not need filesystem or process access.

function search(query)
    if query == nil or query == "" then
        return { results = {} }
    end

    local url = "https://www.google.com/search?tbm=isch&q=" .. html_escape(query)
    local html = http_get(url)
    local results = {}

    -- Google embeds image URLs in the result HTML. This intentionally keeps
    -- only direct image links and de-duplicates them.
    local seen = {}
    for image_url in string.gmatch(html, '"(https?://[^" ]+)"') do
        image_url = image_url:gsub("\\/", "/")
        if not seen[image_url]
            and (image_url:find(".jpg", 1, true)
                or image_url:find(".jpeg", 1, true)
                or image_url:find(".png", 1, true)
                or image_url:find(".webp", 1, true))
        then
            seen[image_url] = true
            table.insert(results, {
                title = query,
                image_url = image_url,
                kind = "image",
            })
        end
    end

    return { results = results }
end
