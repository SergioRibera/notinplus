//! Changing what the texts of a canvas link to: its text boxes and the
//! notes and references of its points and zones.

use notin_plugin::bookmark::SourceRef;

use super::Board;
use crate::doc_op::DocOp;
use crate::place::Zone;

impl Board {
    /// Replace every text `rewrite` has another version of, and point the
    /// references `hit` picks at `target`, or take them away without one.
    /// All of it undoes as one step. `false` when nothing changed.
    #[sismo::function("canvas::change_links")]
    pub fn change_links(
        &mut self,
        rewrite: impl Fn(&str) -> Option<String>,
        hit: impl Fn(&SourceRef) -> bool,
        target: Option<&SourceRef>,
    ) -> bool {
        if self.is_read_only() {
            return false;
        }
        // What is being written counts too, and its editor would put the
        // old text back.
        self.end_text_session();
        let now = crate::format::now();
        let mut ops = Vec::new();
        for text in self.doc().layers.iter().flat_map(|layer| &layer.texts) {
            if let Some(markdown) = rewrite(&text.markdown) {
                ops.push(DocOp::UpdateText {
                    id: text.id,
                    markdown,
                    color: text.color,
                });
            }
        }
        for zone in self.doc().zones() {
            if let Some(note) = rewrite(&zone.note) {
                ops.push(DocOp::PutZone {
                    zone: Zone {
                        note,
                        updated_at: now,
                        ..zone.clone()
                    },
                });
            }
        }
        for point in self.doc().bookmarks() {
            let body = rewrite(&point.body);
            if body.is_none() && !point.refs.iter().any(&hit) {
                continue;
            }
            let mut body = body.unwrap_or_else(|| point.body.clone());
            let mut refs = Vec::with_capacity(point.refs.len());
            for old in &point.refs {
                if !hit(old) {
                    refs.push(old.clone());
                } else if let Some(target) = target {
                    refs.push(target.clone());
                } else if let SourceRef::Plugin {
                    selection: Some(said),
                    ..
                } = old
                    && !body.contains(said.as_str())
                {
                    // The words it was pinned on stay in its note.
                    body.insert_str(0, "\n\n");
                    body.insert_str(0, said);
                    body.truncate(body.trim_end().len());
                }
            }
            ops.push(DocOp::UpdateBookmark {
                id: point.id,
                body,
                refs,
                color: point.color,
                updated_at: now,
            });
        }
        if ops.is_empty() {
            return false;
        }
        self.apply_ops_as_one(ops);
        true
    }
}
