## Collections: pieces of other documents gathered by topic.

collections-plugin-name = Collections
collections-plugin-description = Gather highlights, bookmarks, notes and documents by topic.
collections-kind-label = Collection
collections-kind-plural = Collections
collections-entry-subtitle = Gather pieces of your documents by topic
collections-new = New collection
collections-new-hint = Thermodynamics, Sermons, Thesis…
collections-create = Create
collections-topic = Topic
collections-piece-count = { $count ->
    [one] { $count } piece
   *[other] { $count } pieces
}
collections-topic-count = { $count ->
    [one] { $count } topic
   *[other] { $count } topics
}
# $name: a collection; $topic: a topic inside it.
collections-chip-topic = { $name }, { $topic }
# $name: a collection; $piece: how the text of the piece starts.
collections-chip-piece = { $name }: { $piece }
# $name: the collection the piece is in.
collections-hit-piece = Piece of { $name }
# $source: where the piece comes from; $name: the collection it is in.
collections-quoted-piece = { $source }, in { $name }
collections-empty-piece = No text

## Adding to a collection.
collections-add = Add
collections-action = Collection
collections-add-to = Add to collection
collections-search-or-create = Search or create…
collections-suggested = Suggested for this
collections-recent = Recent
collections-cites-this = already uses this document
collections-topic-hint = topic
# $name: what was typed in the search field.
collections-create-named = Create “{ $name }”
collections-why = Why I'm keeping it (optional)
collections-saved-on-tap = Saved as you tap.
collections-first-hint = Type a name to create your first collection.
# $name: a collection.
collections-add-title = Add to { $name }
collections-add-search = Search documents, verses, notes…
collections-add-nothing = Nothing matches that search

## The page of a collection.
collections-filter-all = All
collections-filter-highlights = Highlights
collections-filter-bookmarks = Bookmarks
collections-filter-notes = Notes
collections-filter-documents = Documents
collections-no-topic = No topic
collections-new-topic = New topic
collections-rename-topic = Rename topic
collections-topic-placeholder = Name of the topic
collections-topic-empty = This topic has no pieces yet.
collections-remove-topic = Remove topic
collections-remove-topic-hint = Its pieces stay, under no topic
collections-cite-topic = Cite this topic
collections-more = More options
collections-empty-title = No pieces yet
collections-empty-body = Select text in a PDF, a note or the Bible and choose “Collection”, or use “Add” to find a document.
collections-open-beside = Open beside
collections-cite = Cite
collections-other = Add to another collection
collections-move-topic = Move to a topic
collections-note-add = Add note
collections-note-edit = Edit note
collections-note-title = Why I'm keeping it
collections-remove = Remove from the collection
collections-removed = Piece removed
collections-saved-copy = Saved copy
# $source: a document that is in the trash.
collections-source-trashed = Source in the trash: { $source }

## Collections on Home.
collections-new-card-hint = Or make it as you keep your first piece
collections-no-topics = No topics yet
collections-none-title = Keep together what belongs together
collections-none-body = A collection holds highlights, bookmarks, notes and documents from anywhere, sorted by topic.
