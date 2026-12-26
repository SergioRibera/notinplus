//! The tip each highlight was drawn with, kept beside the strokes.
//!
//! In the document, every entry is `"<stroke id>:<nonce>"` → `["round"]` or
//! `["bevel", degrees]`. The nonce is new each time an entry is written:
//! taking a stroke away removes the entries seen so far, so one that comes
//! back on another device at the same time (an undo, a change of layer)
//! keeps its tip as it keeps its ink. What follows the known values is
//! ignored, and a tip that does not read is as none.

use std::collections::HashMap;

use loro::LoroValue;

use crate::brush::HighlighterTip;
use crate::ids::StrokeId;

const ROUND: &str = "round";
const BEVEL: &str = "bevel";

/// Tips by stroke, with the entries that hold them.
#[derive(Clone, Debug, Default)]
pub(super) struct Tips {
    by_stroke: HashMap<StrokeId, Held>,
}

#[derive(Clone, Debug, Default)]
struct Held {
    /// `None` when no entry of the stroke reads.
    tip: Option<HighlighterTip>,
    entries: Vec<String>,
}

impl PartialEq for Tips {
    /// The same tips, whatever entries hold them.
    fn eq(&self, other: &Self) -> bool {
        let read = |tips: &Self| tips.by_stroke.values().filter(|h| h.tip.is_some()).count();
        read(self) == read(other)
            && self
                .by_stroke
                .iter()
                .all(|(id, held)| held.tip.is_none() || other.get(*id) == held.tip)
    }
}

impl Tips {
    pub(super) fn get(&self, id: StrokeId) -> Option<HighlighterTip> {
        self.by_stroke.get(&id)?.tip
    }

    /// Entries that hold the tip of `id`.
    pub(super) fn entries(&self, id: StrokeId) -> &[String] {
        self.by_stroke
            .get(&id)
            .map_or(&[], |held| held.entries.as_slice())
    }

    pub(super) fn all_entries(&self) -> impl Iterator<Item = &String> {
        self.by_stroke.values().flat_map(|held| &held.entries)
    }

    /// `id` has `tip` now, held by `entry` alone.
    pub(super) fn set(&mut self, id: StrokeId, tip: HighlighterTip, entry: String) {
        self.by_stroke.insert(
            id,
            Held {
                tip: Some(tip),
                entries: vec![entry],
            },
        );
    }

    pub(super) fn remove(&mut self, id: StrokeId) {
        self.by_stroke.remove(&id);
    }

    pub(super) fn clear(&mut self) {
        self.by_stroke.clear();
    }

    /// Take in an entry of the document. Called in the order of the keys,
    /// so every device settles on the same tip if two say different things.
    pub(super) fn read(&mut self, entry: &str, value: Option<&LoroValue>) {
        let Some(id) = stroke_of(entry) else {
            tracing::debug!("highlight tip {entry} is not one this version reads");
            return;
        };
        let held = self.by_stroke.entry(id).or_default();
        held.entries.push(entry.to_owned());
        held.tip = held.tip.or_else(|| read_tip(value?));
    }
}

/// A name for a new entry about `id`.
pub(super) fn new_entry(id: StrokeId) -> String {
    let nonce = uuid::Uuid::new_v4().as_fields().0;
    format!("{}:{nonce:08x}", uuid::Uuid::from_bytes(id.0))
}

fn stroke_of(entry: &str) -> Option<StrokeId> {
    let (id, _) = entry.split_once(':')?;
    uuid::Uuid::parse_str(id)
        .ok()
        .map(|id| StrokeId(*id.as_bytes()))
}

pub(super) fn tip_value(tip: HighlighterTip) -> LoroValue {
    let value: Vec<LoroValue> = match tip {
        HighlighterTip::Round => vec![ROUND.into()],
        HighlighterTip::Bevel { angle_deg } => vec![BEVEL.into(), f64::from(angle_deg).into()],
    };
    value.into()
}

fn read_tip(value: &LoroValue) -> Option<HighlighterTip> {
    let (kind, rest) = value.as_list()?.split_first()?;
    match kind.as_string()?.as_str() {
        ROUND => Some(HighlighterTip::Round),
        BEVEL => {
            #[expect(clippy::cast_possible_truncation, reason = "written from an f32")]
            let angle_deg = *rest.first()?.as_double()? as f32;
            angle_deg
                .is_finite()
                .then_some(HighlighterTip::Bevel { angle_deg })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use loro::LoroValue;

    use crate::brush::{HighlighterTip, Stroke};
    use crate::doc::Doc;
    use crate::doc_op::DocOp;
    use crate::ids::StrokeId;

    /// Two highlights and a pen stroke, from before tips were kept.
    const BEFORE_TIPS: &[u8] = include_bytes!("fixtures/canvas_highlights_v2.bin");

    /// Four highlights: round, bevel at 30, round, bevel at -20.
    const WITH_TIPS: &[u8] = include_bytes!("fixtures/canvas_tips.bin");

    /// [`WITH_TIPS`] after a version from before tips took the first away,
    /// left a piece of the second, shifted the third, put the fourth on a
    /// new layer, drew one more and saved.
    const TIPS_EDITED_BEFORE: &[u8] = include_bytes!("fixtures/canvas_tips_edited_by_v2.bin");

    const ROUND: Option<HighlighterTip> = Some(HighlighterTip::Round);

    #[expect(
        clippy::unnecessary_wraps,
        reason = "compared with what the document says"
    )]
    const fn bevel(angle_deg: f32) -> Option<HighlighterTip> {
        Some(HighlighterTip::Bevel { angle_deg })
    }

    fn open(bytes: &[u8]) -> Doc {
        Doc::from_snapshot(bytes).expect("open")
    }

    fn reopen(doc: &Doc) -> Doc {
        open(&doc.snapshot_bytes().expect("save"))
    }

    fn sync(from: &Doc, to: &mut Doc) {
        let updates = from.updates_since(&to.version()).expect("updates");
        to.import_updates(&updates).expect("import");
    }

    fn tips(doc: &Doc) -> Vec<Option<HighlighterTip>> {
        doc.strokes().map(|s| doc.tip(s.id)).collect()
    }

    fn ids(doc: &Doc) -> Vec<StrokeId> {
        doc.strokes().map(|s| s.id).collect()
    }

    fn put(doc: &mut Doc, layer_id: u32, stroke: Stroke, tip: Option<HighlighterTip>) {
        for op in DocOp::push_stroke(layer_id, stroke, tip) {
            doc.emit(op);
        }
    }

    /// Emit `op` and return what takes it back.
    fn does(doc: &mut Doc, op: DocOp) -> Vec<DocOp> {
        let back = doc.inverse_before_apply(&op);
        doc.emit(op);
        back
    }

    #[test]
    fn a_canvas_from_before_tips_opens_identical_and_is_not_written() {
        let doc = open(BEFORE_TIPS);
        let read = format!(
            "{:#?}\n{:#?}\n{} {}\n",
            doc.brushes, doc.layers, doc.active_layer, doc.next_layer_id
        );
        assert_eq!(read, include_str!("fixtures/canvas_highlights_v2.txt"));
        assert_eq!(tips(&doc), [None; 3]);
        let saved = reopen(&doc);
        assert_eq!(saved, doc);
        assert_eq!(saved.version(), open(BEFORE_TIPS).version());
        assert_eq!(saved.store.tip_count(), 0);
    }

    #[test]
    fn a_version_without_tips_keeps_them() {
        let all = [ROUND, bevel(30.0), ROUND, bevel(-20.0)];
        let mut here = open(WITH_TIPS);
        assert_eq!(tips(&here), all);
        let old = ids(&here);
        let edited = open(TIPS_EDITED_BEFORE);
        let of = |doc: &Doc, id| doc.tip(id);
        assert_eq!(edited.stroke_count(), 4);
        assert_eq!(of(&edited, old[2]), ROUND, "shifted");
        assert_eq!(of(&edited, old[3]), bevel(-20.0), "on another layer");
        assert_eq!(of(&edited, StrokeId([5; 16])), None, "a piece it cut");
        assert_eq!(of(&edited, StrokeId([6; 16])), None, "one it drew");

        // The same by sync, with something drawn here meanwhile.
        let mut stroke = here.find_stroke(old[0]).expect("there").clone();
        stroke.id = StrokeId([7; 16]);
        put(&mut here, 0, stroke, bevel(10.0));
        sync(&edited, &mut here);
        assert_eq!(here.stroke_count(), 5);
        assert_eq!(of(&here, StrokeId([7; 16])), bevel(10.0));
        assert_eq!(of(&here, old[2]), ROUND);
        assert_eq!(of(&here, old[3]), bevel(-20.0));
        assert_eq!(reopen(&here), here);
    }

    #[test]
    fn a_tip_goes_and_comes_back_with_its_stroke() {
        let start = open(WITH_TIPS);
        let gone = ids(&start)[1];
        let mut layered = start.clone();
        layered.emit(DocOp::AddLayer {
            id: 1,
            name: "Two".into(),
        });
        let moved = layered.find_stroke(gone).expect("there").clone();
        layered.emit(DocOp::RemoveStroke { id: gone });
        put(&mut layered, 1, moved, bevel(30.0));
        for (mut doc, op, left) in [
            (start.clone(), DocOp::RemoveStroke { id: gone }, 3),
            (start, DocOp::Clear, 0),
            (layered, DocOp::RemoveLayer { id: 1 }, 3),
        ] {
            let before = doc.clone();
            let back = does(&mut doc, op);
            assert_eq!(doc.stroke_count(), left);
            assert_eq!(doc.store.tip_count(), left, "nothing piles up");
            assert_eq!(reopen(&doc), doc);
            for op in back {
                doc.emit(op);
            }
            let sorted = |doc: &Doc| {
                let mut all: Vec<_> = ids(doc).into_iter().map(|id| (id.0, doc.tip(id))).collect();
                all.sort_by_key(|(id, _)| *id);
                all
            };
            assert_eq!(sorted(&doc), sorted(&before));
            assert_eq!(doc.store.tip_count(), 4);
            assert_eq!(reopen(&doc), doc);
        }
    }

    #[test]
    fn a_stroke_brought_back_while_it_is_deleted_elsewhere_keeps_its_tip() {
        let mut here = open(WITH_TIPS);
        let mut there = here.clone();
        let id = ids(&here)[1];
        // Deleted and undone here, deleted there, neither knowing.
        let back = does(&mut here, DocOp::RemoveStroke { id });
        for op in back {
            here.emit(op);
        }
        there.emit(DocOp::RemoveStroke { id });
        sync(&here, &mut there);
        sync(&there, &mut here);
        assert_eq!(here, there);
        assert_eq!(here.find_stroke(id).map(|s| s.id), Some(id));
        assert_eq!(here.tip(id), bevel(30.0));

        // Deleted on both: nothing is left of it.
        here.emit(DocOp::RemoveStroke { id });
        there.emit(DocOp::RemoveStroke { id });
        sync(&here, &mut there);
        sync(&there, &mut here);
        assert_eq!(here, there);
        assert_eq!(here.store.tip_count(), 3);
    }

    #[test]
    fn a_tip_this_version_cannot_read_is_as_none() {
        let mut doc = open(BEFORE_TIPS);
        let id = ids(&doc)[0];
        let list = |items: Vec<LoroValue>| LoroValue::from(items);
        for value in [
            LoroValue::from(7_i64),
            LoroValue::Null,
            list(vec![]),
            list(vec!["star".into(), 5_i64.into()]),
            list(vec!["bevel".into()]),
            list(vec!["bevel".into(), "x".into()]),
            list(vec!["bevel".into(), f64::NAN.into()]),
            list(vec!["bevel".into(), 1e300.into()]),
        ] {
            let doc = doc.clone();
            doc.store.write_tip(id, value);
            let doc = reopen(&doc);
            assert_eq!(doc.tip(id), None);
            assert_eq!(doc, open(BEFORE_TIPS));
        }
        // More than this version knows about, after what it does.
        doc.store
            .write_tip(id, list(vec!["bevel".into(), 12.0.into(), "soft".into()]));
        doc = reopen(&doc);
        assert_eq!(doc.tip(id), bevel(12.0));
        doc.emit(DocOp::RemoveStroke { id });
        assert_eq!(doc.store.tip_count(), 0);
    }
}
