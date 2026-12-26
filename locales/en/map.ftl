## Link map: every document and how they connect.

map-title = Map
map-back = Back
map-summary = { $documents ->
    [one] { $documents } document
   *[other] { $documents } documents
}, { $connections ->
    [one] { $connections } connection
   *[other] { $connections } connections
}
map-node-document = Document
map-open-beside = Open beside
map-link-with = Link with…
map-empty-title = Nothing to show yet
map-empty-body = When you create documents and link them, you'll see here how they connect.
map-edge-notebook = Notebook
map-edge-link = Link
map-edge-reference = Reference
map-edges-notebook = Notebooks
map-edges-link = Links
map-edges-reference = References

# Words on a line between two documents, seen up close.
map-line-notebook = notebook
map-line-link = linked
map-line-reference = { $count ->
    [one] mention
   *[other] { $count } mentions
}

# On a card, seen up close.
map-card-folder = In { $folder }
map-card-edited = Edited { $when }
map-card-more = { $count } more

map-search = Search the map
map-search-close = Close search
map-search-nothing = No document has that name
map-show = Show
map-show-documents = Documents
map-show-connections = Connections
map-see-list = See as a list
map-see-map = See as a map
map-tidy = Tidy up
map-tidied = Map tidied up
map-undo = Undo
map-places-failed = Where you put the documents could not be saved

map-handle-hint = Drag the dot to link

map-loose = No connections
map-loose-hint = Drag one onto the map to link it.

map-zoom-in = Zoom in
map-zoom-out = Zoom out
map-zoom-level = { $percent }%
map-fit = Show everything
map-minimap = The whole map

## The card of the selected document.

# $kind: the document's kind (e.g. "PDF"); $folder: the folder it is in.
map-card-kind-folder = { $kind }, in { $folder }
map-card-notebook = Notebook
map-card-notebook-of = Notebook of
map-card-links = Links
map-card-mentioned-by = Mentioned by
map-card-mentions = Mentions
map-card-lonely = It is not connected to anything yet.
map-only-this = See only this
map-see-all-documents = See every document
map-words-notebook = its notebook
map-words-notebook-of = this is its notebook
map-words-linked = linked
map-words-mentioned-by = { $count ->
    [one] mentions it once
   *[other] mentions it { $count } times
}
map-words-mentions = { $count ->
    [one] mentioned once
   *[other] mentioned { $count } times
}
# $name: a document; $words: how it is connected ("its notebook").
map-list-tie = { $name }, { $words }
map-linked = Documents linked
map-already-linked = They are already linked

## Exporting a map.
map-export = Export the map
map-export-documents = Map of documents
map-export-collections = Map of collections
map-export-whole = The whole map
map-export-shown = What shows now
map-export-shown-hint = Cut at the edges of the screen
map-export-area = An area
map-export-area-hint = Draw around the cards you want
map-export-area-change = Change
map-export-area-how = Draw around what you want to export, or tap the cards
map-export-area-use = Use these
map-export-related = { $name } and its relations
map-export-cards = { $count ->
    [one] { $count } card
   *[other] { $count } cards
}
map-export-picked = { $count ->
    [one] { $count } card chosen
   *[other] { $count } cards chosen
}
map-export-light = Light
map-export-dark = Dark
map-export-large = It is too large for an image of that size
map-export-large-detail = It will be { $width } by { $height } pixels. A PDF has all of it and reads well up close.
map-export-failed = The map could not be drawn
