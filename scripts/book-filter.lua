-- Pandoc filter for scripts/build-book.sh: repo-relative links become GitHub
-- URLs; LaTeX output uses PNG copies of the SVG figures.
local repo = "https://github.com/nonont1010/bilkrnl/blob/main/"

local function resolve(path) -- relative to docs/book
  local parts = { "docs", "book" }
  for seg in path:gmatch("[^/]+") do
    if seg == ".." then table.remove(parts)
    elseif seg ~= "." then parts[#parts + 1] = seg end
  end
  return table.concat(parts, "/")
end

function Link(el)
  local t = el.target
  if not t:match("^%a+:") and not t:match("^#") then
    el.target = repo .. resolve(t)
  end
  return el
end

function Image(el)
  if FORMAT:match("latex") then
    local name = el.src:match("([^/]+)%.svg$")
    if name then el.src = "figures/" .. name .. ".png" end
  end
  return el
end

-- gfm tables carry no column widths, so long cells run off the page. Give each
-- column a width from its longest cell, damped so short columns stay readable.
function Table(el)
  local n = #el.colspecs
  local max, word = {}, {}
  for i = 1, n do max[i], word[i] = 3, 3 end
  local function scan(rows)
    for _, row in ipairs(rows) do
      for i, cell in ipairs(row.cells) do
        local text = pandoc.utils.stringify(cell.contents)
        max[i] = math.max(max[i], utf8.len(text))
        for w in text:gmatch("%S+") do word[i] = math.max(word[i], utf8.len(w)) end
      end
    end
  end
  scan(el.head.rows)
  for _, body in ipairs(el.bodies) do scan(body.body) end
  local raw, total, natural = {}, 0, 0
  for i = 1, n do
    natural = natural + max[i]
    raw[i] = math.max(math.min(max[i], 60) ^ 0.7, math.min(word[i], 24) * 0.55)
    total = total + raw[i]
  end
  if natural + 3 * n <= 70 then return nil end
  for i = 1, n do el.colspecs[i][2] = raw[i] / total end
  return el
end

-- Digests are longer than a line; let LaTeX break them anywhere.
function Code(el)
  if FORMAT:match("latex") and el.text:match("^%x+$") and #el.text >= 32 then
    return pandoc.RawInline("latex", "\\texttt{\\seqsplit{" .. el.text .. "}}")
  end
end
