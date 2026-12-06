-- Deterministic plugin used to test multi-page comic results.
-- The query is intentionally ignored so the result is always reproducible.

function search(query)
    local pages = {
        "https://thumb.wikimedia.org/wikipedia/commons/thumb/f/fc/Flag_of_Mexico.svg/3840px-Flag_of_Mexico.svg.png",
        "https://upload.wikimedia.org/wikipedia/commons/thumb/a/a4/Flag_of_the_United_States.svg/3840px-Flag_of_the_United_States.svg.png",
        "https://upload.wikimedia.org/wikipedia/commons/thumb/c/cf/Flag_of_Canada.svg/3840px-Flag_of_Canada.svg.png",
        "https://upload.wikimedia.org/wikipedia/commons/thumb/0/05/Flag_of_Brazil.svg/3840px-Flag_of_Brazil.svg.png",
        "https://upload.wikimedia.org/wikipedia/commons/thumb/9/9e/Flag_of_Japan.svg/3840px-Flag_of_Japan.svg.png"
    }

    return {
        results = {
            {
                title = "Flags",
                image_url = pages[1],
                pages = pages,
                kind = "comic"
            }
        }
    }
end
