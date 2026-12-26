## Library names made by the app (src/library.rs).

# Stored as the name of a duplicated document.
library-item-copy-name = { $name } (copy)
# Stored as the name of a duplicated desk.
library-desk-copy-name = Copy of { $name }
# What this device has open outside a named desk.
library-open-desk = Open tabs
# $date: day and month a desk without a name was made.
library-desk-dated = Desk of { $date }
library-empty-desk = Empty desk
# Title of an unnamed desk: its first document's name and how many more it holds.
library-desk-title-more = { $count ->
    [one] { $first } and 1 more
   *[other] { $first } and { $count } more
}
library-shared-with-me = Shared with me
