-- Stage 0, run once per chapter file: shift the author's headings down one level (a chapter's
-- own `#` is a section) and put the chapter title (front matter `title:`) in front as the
-- level-1 header carrying the chapter's slug as its identifier.
local stringify = pandoc.utils.stringify

function Pandoc(doc)
  local slug = stringify(doc.meta['guide-slug'])
  local kind = stringify(doc.meta['guide-kind'])
  local file = stringify(doc.meta['guide-file'])
  local shifted = doc.blocks:walk({
    Header = function(h)
      h.level = math.min(h.level + 1, 6)
      return h
    end
  })
  local classes = {'guide-chapter'}
  if kind == 'front' or kind == 'back' then table.insert(classes, 'unnumbered') end
  if kind == 'appendix' then table.insert(classes, 'appendix') end
  local title = doc.meta.title
  local inlines
  if type(title) == 'table' and title.t == 'MetaInlines' then
    inlines = pandoc.Inlines(title)
  else
    inlines = pandoc.Inlines({pandoc.Str(stringify(title))})
  end
  local head = pandoc.Header(1, inlines, pandoc.Attr(slug, classes, {{'data-file', file}}))
  local blocks = pandoc.List({head})
  blocks:extend(shifted)
  -- only the chapter's own content leaves this stage; the guide-* keys are build plumbing
  return pandoc.Pandoc(blocks, pandoc.Meta({}))
end
