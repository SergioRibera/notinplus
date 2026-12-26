## Desk: panes with tabs, the document panel and the command palette.

mesa-draft-discarded = Draft discarded
# $count: drafts with something written in the pane being closed.
mesa-draft-save = { $count ->
    [one] Save draft
   *[other] Save { $count } drafts
}
# $date: day and month the draft was saved (e.g. "29/10").
mesa-draft-name = Draft { $date }
# $name: name the draft was saved under.
mesa-draft-saved = “{ $name }” saved
mesa-failed-title = Couldn't open the desk
mesa-gone-title = This desk no longer exists
mesa-gone-body = It was deleted on this or another device.
mesa-go-home = Go home

mesa-bar-back-home = Back to home
# $count: people working on this desk's documents right now.
mesa-bar-people = { $count ->
    [one] { $count } person on the desk
   *[other] { $count } people on the desk
}
mesa-more-actions = More actions

mesa-tab-close = Close tab
mesa-tab-gone = Gone
mesa-tab-draft = Draft
mesa-tab-annotation = Annotation
mesa-pane-other = Other pane
mesa-pane-close = Close pane
# $count: tabs the pane had.
mesa-pane-closed = Pane closed with { $count ->
    [one] { $count } tab
   *[other] { $count } tabs
}
mesa-pane-empty-title = Empty pane
mesa-pane-empty-body = Open a document here, or a draft to write something quickly.
mesa-pane-open-document = Open document

mesa-notice-this-document = This document
mesa-notice-offline = Offline. Keep working; it syncs when you're back.
# $owner: name of the person who runs the shared session.
mesa-notice-read-only = You can only view. { $owner } runs this session.
mesa-notice-trashed = “{ $name }” is in the trash
# $days: days left before it is deleted automatically.
mesa-notice-trashed-days = “{ $name }” is in the trash. { $days ->
    [one] { $days } more day
   *[other] { $days } more days
}
mesa-notice-restore = Restore
mesa-notice-gone = { $name } was deleted forever on another device.

mesa-cmd-draft-here = Draft in this pane
mesa-cmd-notebook = { -notebook }
mesa-cmd-link-with = Link with…
mesa-cmd-share = Share…
mesa-cmd-export = Export…
mesa-cmd-edit = Edit…
mesa-cmd-link-map = Link map
mesa-cmd-new-desk = New desk

mesa-palette-placeholder = Search or do something… (“/pdf” filters by type)
# $query: what the user typed.
mesa-palette-no-results = Nothing for “{ $query }”
# $kinds: plural name of a document kind (e.g. "PDFs").
mesa-palette-only-kind = Only { $kinds }
mesa-palette-actions = Actions
mesa-palette-recent = Recent
mesa-palette-documents = Documents
mesa-palette-document = Document

mesa-panel-contents = Contents
mesa-panel-bookmarks = Bookmarks
mesa-panel-links = Links
mesa-panel-search-contents = Search the contents
mesa-panel-search-bookmarks = Search bookmarks
mesa-panel-bookmarks-all = All
# $n: which of the colours, from the first one.
mesa-panel-bookmarks-color = Color { $n }
mesa-panel-bookmarks-empty = No bookmarks. Press and hold on the text or the page to add one.
mesa-panel-none-title = Choose a document
mesa-panel-none-body = The panel shows the document in the focused pane.

mesa-links-notebooks = Notebooks
mesa-links-notebooks-empty = No notebooks yet.
mesa-links-new-notebook = New notebook
mesa-links-linked = Linked
mesa-links-linked-empty = It isn't linked to anything.
mesa-links-mentions = Mentioned by
mesa-links-mentions-empty = No document cites it yet.

mesa-outline-collapse = Collapse
mesa-outline-expand = Expand
mesa-outline-empty = This document has no outline.
mesa-outline-no-match = Nothing with that name.
# $owner: who organizes.
mesa-notice-paused = { $owner } is away. The session goes on when they are back.
mesa-notice-see-session = See session
mesa-bar-options = Switch desk
mesa-bar-share = Share desk
mesa-bar-save = Save as a desk
mesa-open-desk-hint = What you open stays here. Save it as a desk if you want to come back to this group.
mesa-landed-tab = No room for another pane: opened as a tab
mesa-landed-beside = No room below: opened at the side
mesa-landed-below = No room at the side: opened below
mesa-tab-new = Open another document
mesa-ghost-tab = Opens as a tab
mesa-ghost-beside = Opens at the side
mesa-ghost-below = Opens below
mesa-open-as-tab = As a tab
mesa-open-beside = At the side
mesa-open-below = Below
mesa-lands-tab = No room for another pane: it will open as a tab.
mesa-lands-beside = No room below: it will open at the side.
mesa-lands-below = No room at the side: it will open below.
mesa-open-create = Create
# $name: what the user typed.
mesa-open-create-named = Create “{ $name }”
mesa-open-already = Open in this desk
mesa-open-key-open = opens
mesa-open-key-place = changes where
mesa-menu-tab = Tab
mesa-menu-pane = Pane
mesa-menu-open-beside = Open at the side…
mesa-menu-open-below = Open below…
mesa-menu-duplicate-view = Duplicate view
mesa-menu-move-pane = Move to another pane…
mesa-menu-move-desk = Move to another desk…
mesa-menu-close-others = Close the others
mesa-menu-next-pane = Go to the next pane
mesa-pane-map-here = It is here
# $title: desk name.
mesa-tab-moved = Moved to “{ $title }”
mesa-tab-moved-go = Go
mesa-drop-tab = Add to this pane
# $title: document the pane shows.
mesa-drop-left = Open left of { $title }
# $title: document the pane shows.
mesa-drop-right = Open right of { $title }
# $title: document the pane shows.
mesa-drop-top = Open above { $title }
# $title: document the pane shows.
mesa-drop-bottom = Open below { $title }
mesa-missing-remove = Remove from the desk
mesa-bar-search = Search or do something
mesa-document-panel = Index
mesa-panel-sheet-title = Index
# $count: documents open in the desk.
mesa-bar-opened = Open: { $count }
mesa-opened-title = Open
mesa-opened-another = Open another
mesa-opened-hint = Swipe a row to close it. It can be undone.
mesa-opened-none = Nothing is open.
# $title: document in the tab.
mesa-tab-closed = Closed “{ $title }”
mesa-menu-share-desk = Share desk…
mesa-menu-save-desk = Save as a desk…
mesa-palette-within = In this document
# $text: what was typed. $name: the document.
mesa-palette-within-row = Find “{ $text }” in { $name }
