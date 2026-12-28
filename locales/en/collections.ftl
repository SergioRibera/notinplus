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

## Relations between collections.
collections-relate = Relate
collections-relate-with = Relate with…
# $name: a collection or a topic.
collections-relate-title = Relate { $name } with…
collections-relate-search = Search collections and topics…
collections-relate-nothing = There is no other collection to relate it to
collections-already-related = They are already related
collections-related-to = Related to
collections-related-count = related to { $count }
collections-yours = Your relations
collections-see-map = See on the map
collections-map = Map of collections
collections-map-short = Map
collections-open-related = Open the collection
collections-pieces = Pieces
collections-relations = Relations
collections-unrelated-title = Not related to anything yet
collections-unrelated-body = Join it to another collection to see how your subjects connect.
collections-line-title = Relation
collections-line-gone = This relation is no longer there.
collections-line-no-phrase = No phrase, tap to add one
collections-line-arrow = Draw an arrow
collections-line-invert = Swap the ends
collections-line-change = Edit relation
collections-line-erase = Remove relation
collections-line-erased = Relation removed
collections-phrase-title = What the relation says
collections-phrase-placeholder = explains, contradicts, comes before…
collections-phrase-none = No phrase
collections-phrase-used = Is used in
collections-phrase-basis = Is the basis of
collections-phrase-part = Is part of
collections-phrase-other = Another phrase…
# $from, $to: collections or topics.
collections-line-plain = { $from } and { $to } are related
collections-line-used = { $from } is used in { $to }
collections-line-basis = { $from } is the basis of { $to }
collections-line-part = { $from } is part of { $to }
# Over the line that joins two collections on the map.
collections-over-used = is used in
collections-over-basis = is the basis of
collections-over-part = is part of
collections-over-none = + Add phrase
# $name: the collection or topic on the other end of the relation.
collections-chip-used-in = Is used in { $name }
collections-chip-uses = Uses { $name }
collections-chip-basis-of = Is the basis of { $name }
collections-chip-based-on = Is based on { $name }
collections-chip-part-of = Is part of { $name }
collections-chip-includes = Includes { $name }

## Relations the app proposes.
collections-proposed = Suggested by the app
collections-proposed-title = Relate these two?
collections-proposed-count = { $count ->
    [one] { $count } suggested relation
   *[other] { $count } suggested relations
}
collections-proposal-answered = Done, there is nothing left to decide here.
# $name: a collection; $why: the reason in a few words, such as "2 pieces in common".
collections-banner = Possible relation with { $name }: { $why }
# $why: the reason in a few words, such as "2 pieces in common".
collections-over-proposed = suggested: { $why }
collections-see = See
collections-dismiss = Dismiss
collections-dismissed = It won't be suggested again
collections-why-title = Why
collections-why-shared = { $count ->
    [one] They share { $count } piece
   *[other] They share { $count } pieces
}
# $from, $to: documents.
collections-why-cites = “{ $from }” cites “{ $to }”
collections-why-linked = “{ $from }” and “{ $to }” are linked
collections-why-words = Words in common: { $words }
collections-short-shared = { $count ->
    [one] { $count } piece in common
   *[other] { $count } pieces in common
}
collections-short-cites = { $count ->
    [one] a document of one cites the other's
   *[other] { $count } documents cite each other
}
collections-short-words = words in common

## The map of collections.
# $collections, $relations: how many there are.
collections-map-summary = { $collections ->
    [one] { $collections } collection
   *[other] { $collections } collections
}, { $relations ->
    [one] { $relations } relation
   *[other] { $relations } relations
}
collections-map-search = Filter by content
collections-map-search-nothing = No collection has that
# On the card of a collection, how many of its pieces have what is searched.
collections-map-found = { $count ->
    [one] { $count } piece has it
   *[other] { $count } pieces have it
}
collections-map-suggestions-hide = Hide the app's suggestions
collections-map-suggestions-show = Show the app's suggestions
collections-map-handle-hint = Drag the dot to relate
# Over the line that stands for every relation of two collections.
collections-over-many = { $count ->
    [one] { $count } relation
   *[other] { $count } relations
}
collections-map-row-hint = Drag the dot or use “Relate with…”
# $name: the collection or the topic the line would land on.
collections-map-drop = Relate with { $name }
collections-map-drop-existing = Open the relation with { $name }
collections-map-same-topics = These topics are already in the same collection
collections-map-own-collection = This topic is already part of this collection
# $name: the collection of the topic; $pieces: how many pieces the topic has.
collections-map-topic-of = Topic of { $name }, { $pieces ->
    [one] { $pieces } piece
   *[other] { $pieces } pieces
}
collections-map-topics = Topics
collections-map-whole = See the whole collection
# Instead of the name of the collection being looked at, at the start and at the end of a sentence.
collections-whole-start = The whole collection
collections-whole-end = the whole collection
collections-relate-read-only = Both are read-only, so they cannot be related
