-- Single-comic gallery-dl plugin.
-- gallery-dl.exe must be installed and available on PATH.
-- The search term is passed to: gallery-dl.exe -G <TERM>

function search(query)
    local output = gallery_dl_search(query)
    local pages = {}

    for line in string.gmatch(output, "[^\r\n]+") do
        if string.match(line, "^https?://") then
            table.insert(pages, line)
        end
    end

    if #pages == 0 then
        return { results = {} }
    end

    return {
        results = {
            {
                title = query,
                image_url = pages[1],
                pages = pages,
                kind = "comic"
            }
        }
    }
end
