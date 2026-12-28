//! What other programs may do with the Bible: read a passage and look for
//! words, in the translations the person installed.

use std::sync::Arc;

use notin_i18n::tr;
use notin_sdk::actions::{
    ActionFailure, ActionValues, DocumentAccess, FieldType, OfferedAction, OfferedEffect,
    PluginActions,
};

use crate::anchor::BibleAnchor;
use crate::kind::BibleKind;

const READ: &str = "read-passage";
const SEARCH: &str = "search";
/// Most verses a search gives.
const MOST_VERSES: usize = 30;

/// The actions of the Bible.
#[derive(Debug)]
pub struct BibleActions(pub Arc<BibleKind>);

impl BibleActions {
    /// The translation asked for, or the one the person reads.
    fn translation(&self, values: &ActionValues) -> Result<String, ActionFailure> {
        let Some(wanted) = values.text("translation") else {
            return self
                .0
                .default_bible()
                .ok_or_else(|| ActionFailure::NotFound("no translation is installed".to_owned()));
        };
        let installed = self
            .0
            .db()
            .list_bibles()
            .map_err(|err| ActionFailure::Failed(err.to_string()))?;
        installed
            .iter()
            .find(|bible| {
                [&bible.id, &bible.abbrev, &bible.name_local]
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(wanted))
            })
            .map(|bible| bible.id.clone())
            .ok_or_else(|| {
                let names: Vec<&str> = installed.iter().map(|b| b.abbrev.as_str()).collect();
                ActionFailure::NotFound(format!(
                    "“{wanted}” is not installed; there is {}",
                    names.join(", ")
                ))
            })
    }

    fn read(&self, bible: &str, reference: &str) -> Result<String, ActionFailure> {
        let anchor = crate::resolver::resolve(self.0.db(), bible, reference).ok_or_else(|| {
            ActionFailure::NotFound(format!(
                "“{reference}” is not a passage of this translation; write one like JHN 3:16-18"
            ))
        })?;
        self.0
            .passage_quote(&[anchor])
            .map(|quote| format!("{}\n\n({})", quote.body, quote.source))
            .ok_or_else(|| ActionFailure::NotFound(format!("“{reference}” has no text")))
    }

    fn search(&self, bible: &str, query: &str) -> Result<String, ActionFailure> {
        let places = self
            .0
            .db()
            .search_places(bible, query)
            .map_err(|err| ActionFailure::Failed(err.to_string()))?;
        if places.is_empty() {
            return Ok("No verse has those words.".to_owned());
        }
        let mut lines: Vec<String> = places
            .iter()
            .take(MOST_VERSES)
            .map(|(book, chapter, verse)| {
                let anchor = BibleAnchor::single_verse(bible, book, *chapter, *verse);
                let text = self.0.verses(&anchor);
                let text = text.first().map_or("", |(_, text)| text.trim());
                format!("- {}: {text}", self.0.label(&anchor))
            })
            .collect();
        if places.len() > MOST_VERSES {
            lines.push(format!(
                "\n{} verses more have them.",
                places.len() - MOST_VERSES
            ));
        }
        Ok(lines.join("\n"))
    }
}

impl PluginActions for BibleActions {
    fn list(&self) -> Vec<OfferedAction> {
        const TRANSLATION: &str = "Abbreviation of an installed translation, such as RV1960. \
             Without it, the one the person reads.";
        if self.0.default_bible().is_none() {
            return Vec::new();
        }
        vec![
            OfferedAction::new(
                READ,
                tr!("plugin-action-read"),
                "Gives the text of a passage of the Bible in a translation the person has, with \
                 its reference.",
                OfferedEffect::Read,
            )
            .required(
                "reference",
                FieldType::Text,
                "One passage: JHN 3:16, PSA 23 or 1CO 13:4-7. Names in the language of the \
                 translation work too.",
            )
            .optional("translation", FieldType::Text, TRANSLATION),
            OfferedAction::new(
                SEARCH,
                tr!("plugin-action-search"),
                "Finds the verses of the Bible that have some words, in the language of the \
                 translation, and gives their text.",
                OfferedEffect::Read,
            )
            .required("query", FieldType::Text, "The words to find.")
            .optional("translation", FieldType::Text, TRANSLATION),
        ]
    }

    #[cfg_attr(feature = "sismo", sismo::function("bible::action_run"))]
    fn run(
        &self,
        id: &str,
        values: &ActionValues,
        _documents: &dyn DocumentAccess,
    ) -> Result<String, ActionFailure> {
        let bible = self.translation(values)?;
        let missing = |name: &str| ActionFailure::InvalidArguments(format!("{name} is missing"));
        match id {
            READ => self.read(
                &bible,
                values
                    .text("reference")
                    .ok_or_else(|| missing("reference"))?,
            ),
            SEARCH => self.search(
                &bible,
                values.text("query").ok_or_else(|| missing("query"))?,
            ),
            _ => Err(ActionFailure::NotFound(format!(
                "there is no action “{id}”"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notin_sdk::actions::FieldValue;
    use notin_sdk::doc::DocId;

    struct NoDocuments;

    impl DocumentAccess for NoDocuments {
        fn read(&self, _: DocId) -> Result<(), ActionFailure> {
            Err(ActionFailure::Denied)
        }

        fn change(&self, _: DocId) -> Result<(), ActionFailure> {
            Err(ActionFailure::Denied)
        }
    }

    #[test]
    fn a_passage_is_read_with_its_reference() {
        let db = crate::db::Db::in_memory().unwrap();
        crate::db::test_support::install_sample_bible(
            &db,
            "spa_x",
            &[
                ("JHN", 3, 16, "Porque de tal manera"),
                ("JHN", 3, 17, "Porque no envió"),
            ],
        );
        let actions = BibleActions(Arc::new(BibleKind::new(db, crate::new_shared())));
        let run = |id: &str, name: &str, value: &str| {
            let values = ActionValues(vec![
                (name.to_owned(), FieldValue::Text(value.to_owned())),
                (
                    "translation".to_owned(),
                    FieldValue::Text("spa_x".to_owned()),
                ),
            ]);
            actions.run(id, &values, &NoDocuments)
        };
        assert_eq!(
            run(READ, "reference", "jhn 3:16").unwrap(),
            "Porque de tal manera\n\n(JHN 3:16 (spa_x))"
        );
        assert!(matches!(
            run(READ, "reference", "jhn 9:1"),
            Err(ActionFailure::NotFound(_))
        ));
        assert!(run(SEARCH, "query", "envió").unwrap().contains("JHN 3:17"));
    }
}
