//! Finding documents for a client.

use std::collections::HashMap;
use std::sync::Once;

use istmo_app_actions::Access;
use notin_plugin::bookmark::SourceRef;

use super::access::Shelf;
use super::{Found, FoundDocument, FoundPlace, Search};
use crate::library::{Item, ItemId, LibraryData};

/// Said with every search of a client that does not see it all. It is the
/// same whether something was left out or not.
pub(super) const ONLY_WHAT_IT_MAY_SEE: &str =
    "Only what the person lets this client read was searched. request-access asks them for more.";

const DEFAULT_LIMIT: usize = 20;
const MOST: usize = 100;
/// Places looked at in each kind of document, before leaving out those the
/// client may not read: few would let one crowd out the rest.
const MOST_HITS: usize = 10_000;
/// Most places told for each document.
const MOST_PLACES: usize = 5;

/// A document that matched, with where.
pub(super) struct Match<'a> {
    pub(super) item: &'a Item,
    places: Vec<FoundPlace>,
}

/// The documents that have `query`, best first; without it, the ones changed
/// last. Whoever may see them is not looked at.
pub(super) fn documents<'a>(data: &'a LibraryData, query: &str) -> Vec<Match<'a>> {
    if query.is_empty() {
        let mut items: Vec<&Item> = data.live_items().collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.updated_at));
        return items
            .into_iter()
            .map(|item| Match {
                item,
                places: Vec::new(),
            })
            .collect();
    }
    index_everything();
    let results = crate::search::run_up_to(query, data, MOST_HITS);
    let mut order: Vec<ItemId> = results.documents.iter().map(|found| found.item).collect();
    let mut places: HashMap<ItemId, Vec<FoundPlace>> = HashMap::new();
    for hit in results.groups.into_iter().flat_map(|group| group.hits) {
        // What belongs to no document, like the text of a Bible, is not of
        // the library.
        let SourceRef::Plugin { item, .. } = hit.target else {
            continue;
        };
        let item = ItemId(item);
        let of_item = places.entry(item).or_insert_with(|| {
            if !order.contains(&item) {
                order.push(item);
            }
            Vec::new()
        });
        if of_item.len() < MOST_PLACES {
            of_item.push(FoundPlace {
                title: hit.title,
                text: hit.snippet,
            });
        }
    }
    order
        .into_iter()
        .filter_map(|id| {
            Some(Match {
                item: data.item(id).filter(|item| item.trashed.is_none())?,
                places: places.remove(&id).unwrap_or_default(),
            })
        })
        .collect()
}

pub(super) fn run(shelf: &Shelf<'_>, input: &Search) -> Found {
    let limit = input
        .limit
        .and_then(|limit| usize::try_from(limit).ok())
        .unwrap_or(DEFAULT_LIMIT)
        .min(MOST);
    let query = input.query.as_deref().map_or("", str::trim);
    let documents = documents(&readable(shelf), query)
        .into_iter()
        .take(limit)
        .map(|found| FoundDocument {
            document: found.item.id.to_string(),
            name: found.item.name.clone(),
            kind: kind_name(&found.item.kind.plugin_id).to_owned(),
            folder: shelf.folder_names(found.item.folder),
            changed: i64::try_from(found.item.updated_at / 1000).unwrap_or(i64::MAX),
            places: found.places,
        })
        .collect();
    Found { documents }
}

/// The library with only the documents the client may read, so that nothing
/// about the others changes what it finds.
fn readable(shelf: &Shelf<'_>) -> LibraryData {
    let mut data = shelf.data().clone();
    if !shelf.sees_everything() {
        data.keep_items(|item| shelf.allows_document(item, Access::Read));
    }
    data
}

/// The word a client reads for a kind of document.
pub(super) fn kind_name(plugin: &str) -> &str {
    match plugin {
        notin_notes::KIND_ID => "note",
        crate::plugins::builtin::canvas::KIND => "canvas",
        crate::plugins::builtin::pdf::KIND => "pdf",
        crate::collections::KIND => "collection",
        other => other,
    }
}

/// A window indexes the library as it opens. Without one, the first search
/// does.
fn index_everything() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !super::window::is_open() {
            crate::plugins::content::index_library_now();
        }
    });
}
