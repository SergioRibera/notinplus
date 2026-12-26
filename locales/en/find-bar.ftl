## The bar that looks for words in the open document (src/find.rs).

find-bar-open = Find in the document
find-bar-hint = Search in the document
# $at: the one that shows, $count: how many there are.
find-bar-count = { $at } of { $count }
# $count: how many there are, none of them showing yet.
find-bar-total = { $count ->
    [one] { $count } result
   *[other] { $count } results
}
find-bar-none = Nothing
find-bar-searching = Searching
find-bar-no-text = This document has no text to search. It may be a scan.
find-bar-everywhere = Search everywhere
find-bar-previous = Previous
find-bar-next = Next
find-bar-close = Close the search
