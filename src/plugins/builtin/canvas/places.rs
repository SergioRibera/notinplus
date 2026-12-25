//! Points and zones of every canvas, for search, chips and `/ref`.
//!
//! The names, the zones and what deleted places left come from the ink
//! document itself, not from the summary the shell keeps of it
//! ([`super::CanvasContent`]): versions of the app that do not know about
//! them write that summary too, and would drop them.

use freya::icons::lucide;
use freya::prelude::Bytes;
use notin_i18n::tr;
use notin_plugin::doc::DocId;

use super::{CanvasContent, CanvasMark};
use crate::doc::Places;
use crate::ids::BookmarkId;
use crate::place::{Frame, PLACE_COLORS, Trace, Zone};

/// A point or a zone, as other documents see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: [u8; 16],
    pub name: Option<String>,
    /// Markdown.
    pub note: String,
    pub color: Option<[u8; 3]>,
    pub updated_at: u64,
    /// What a zone covers; `None` for a point.
    pub zone: Option<Frame>,
}

impl Place {
    /// Its name, else how its note starts, else what it is.
    #[must_use]
    pub fn title(&self) -> String {
        self.name
            .clone()
            .or_else(|| first_line(&self.note))
            .unwrap_or_else(|| self.what())
    }

    /// A drop, or the corners of a zone.
    #[must_use]
    pub fn icon(&self) -> Bytes {
        if self.zone.is_some() {
            lucide::scan()
        } else {
            lucide::map_pin()
        }
    }

    /// Its colour, or the one places have before one is chosen.
    #[must_use]
    pub fn tint(&self) -> [u8; 3] {
        let [r, g, b, _] = PLACE_COLORS[0];
        self.color.unwrap_or([r, g, b])
    }

    /// "Punto" or "Zona".
    #[must_use]
    pub fn what(&self) -> String {
        if self.zone.is_some() {
            tr!("plugins-canvas-zone")
        } else {
            tr!("plugins-canvas-bookmark")
        }
    }

    /// Name and note together, as markdown.
    #[must_use]
    pub fn text(&self) -> String {
        named_note(self.name.as_deref().unwrap_or_default(), &self.note)
    }
}

/// What is known of the place a link points at.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Here(Place),
    /// Deleted; what it left.
    Gone(Trace),
}

/// The places of one canvas.
#[derive(Clone, Debug, Default)]
pub struct CanvasPlaces {
    pub doc: DocId,
    /// Name of the canvas.
    pub name: String,
    pub places: Vec<Place>,
    traces: Vec<([u8; 16], Trace)>,
}

impl CanvasPlaces {
    /// The points of `content` with what `stored` adds to them, then the
    /// zones.
    #[must_use]
    pub fn new(doc: DocId, name: &str, content: &CanvasContent, stored: &Places) -> Self {
        let points = content
            .marks
            .iter()
            .filter(|mark| {
                let id = BookmarkId(mark.bookmark);
                !stored.zones.iter().any(|zone| zone.id == id) && !stored.traces.contains_key(&id)
            })
            .map(|mark| point(mark, stored.names.get(&BookmarkId(mark.bookmark))));
        Self {
            doc,
            name: name.to_owned(),
            places: points.chain(stored.zones.iter().map(zone)).collect(),
            traces: stored
                .traces
                .iter()
                .map(|(id, trace)| (id.0, trace.clone()))
                .collect(),
        }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.places.is_empty() && self.traces.is_empty()
    }

    #[must_use]
    pub fn get(&self, id: [u8; 16]) -> Option<&Place> {
        self.places.iter().find(|place| place.id == id)
    }

    /// Place `id`, here or deleted.
    #[must_use]
    pub fn find(&self, id: [u8; 16]) -> Option<Found> {
        self.get(id).cloned().map(Found::Here).or_else(|| {
            self.traces
                .iter()
                .find(|(gone, _)| *gone == id)
                .map(|(_, trace)| Found::Gone(trace.clone()))
        })
    }
}

fn point(mark: &CanvasMark, name: Option<&String>) -> Place {
    Place {
        id: mark.bookmark,
        name: name.cloned(),
        note: name
            .and_then(|name| mark.body.strip_prefix(name.as_str()))
            .unwrap_or(&mark.body)
            .trim_start_matches('\n')
            .to_owned(),
        color: mark.color,
        updated_at: mark.updated_at,
        zone: None,
    }
}

fn zone(zone: &Zone) -> Place {
    Place {
        id: zone.id.0,
        name: (!zone.name.is_empty()).then(|| zone.name.clone()),
        note: zone.note.clone(),
        color: zone.color.map(|[r, g, b, _]| [r, g, b]),
        updated_at: zone.updated_at,
        zone: Some(zone.frame),
    }
}

/// `note` under `name`; either may be empty. The name is the first line,
/// which is what versions without names show as the title.
pub(super) fn named_note(name: &str, note: &str) -> String {
    match (name.is_empty(), note.is_empty()) {
        (true, _) => note.to_owned(),
        (false, true) => name.to_owned(),
        (false, false) => format!("{name}\n\n{note}"),
    }
}

/// First line with something in it, without the marks of a heading.
#[must_use]
pub fn first_line(markdown: &str) -> Option<String> {
    markdown
        .lines()
        .map(|line| line.trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}
