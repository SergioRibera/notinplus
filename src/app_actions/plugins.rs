//! The actions of plugins, which are known only while the app runs.

use istmo_app_actions::serde_json::{Map, Value, json};
use istmo_app_actions::{
    Access, ActionContext, ActionError, Arguments, BoxFuture, DynamicAction, DynamicActions,
    Effect, Outcome,
};
use notin_plugin::actions::{
    ActionFailure, ActionField, ActionValues, DocumentAccess, FieldType, FieldValue, OfferedAction,
    OfferedEffect, PluginActions,
};
use notin_plugin::doc::DocId;

use super::access::Shelf;
use super::window::Edit;
use crate::library::ItemId;
use crate::plugins::{catalog, host};

/// What the plugins that are turned on offer.
pub(super) struct Plugins;

/// The id of an action of a plugin among those of the app.
fn full_id(plugin: &str, action: &str) -> String {
    let plugin: String = plugin
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            c if c.is_ascii_lowercase() || c.is_ascii_digit() => c,
            _ => '-',
        })
        .collect();
    format!("{plugin}-{action}")
}

/// Each action of the plugins that are on, with who runs it.
fn offered() -> Vec<(String, OfferedAction, std::sync::Arc<dyn PluginActions>)> {
    // The first use of the catalog is what installs the plugins.
    let active: Vec<String> = catalog::catalog()
        .plugins()
        .iter()
        .filter(|plugin| plugin.is_active())
        .map(|plugin| plugin.info.id.to_string())
        .collect();
    host::offered_actions()
        .into_iter()
        .filter(|(plugin, _)| active.contains(plugin))
        .flat_map(|(plugin, actions)| {
            actions
                .list()
                .into_iter()
                .map(move |action| {
                    let id = full_id(&plugin, &action.id);
                    (id, action, std::sync::Arc::clone(&actions))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn schema(fields: &[ActionField]) -> Value {
    let properties: Map<String, Value> = fields
        .iter()
        .map(|field| {
            let kind = match field.kind {
                FieldType::Text => "string",
                FieldType::Number => "integer",
                FieldType::Switch => "boolean",
            };
            let property = json!({"type": kind, "description": field.description});
            (field.name.clone(), property)
        })
        .collect();
    let required: Vec<&str> = fields
        .iter()
        .filter(|field| field.required)
        .map(|field| field.name.as_str())
        .collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The arguments as the plugin declared them.
fn values(fields: &[ActionField], arguments: &Value) -> Result<ActionValues, ActionError> {
    let wrong = |text: String| ActionError::InvalidArguments(text);
    let given = arguments.as_object().cloned().unwrap_or_default();
    if let Some(unknown) = given
        .keys()
        .find(|name| fields.iter().all(|field| field.name != **name))
    {
        return Err(wrong(format!("there is no argument “{unknown}”")));
    }
    if let Some(missing) = fields
        .iter()
        .find(|field| field.required && given.get(&field.name).is_none_or(Value::is_null))
    {
        return Err(wrong(format!("{} is missing", missing.name)));
    }
    fields
        .iter()
        .filter_map(|field| Some((field, given.get(&field.name).filter(|v| !v.is_null())?)))
        .map(|(field, value)| {
            let value = match field.kind {
                FieldType::Text => value.as_str().map(|text| FieldValue::Text(text.to_owned())),
                FieldType::Number => value.as_i64().map(FieldValue::Number),
                FieldType::Switch => value.as_bool().map(FieldValue::Switch),
            };
            let value = value.ok_or_else(|| wrong(format!("{} has another type", field.name)))?;
            Ok((field.name.clone(), value))
        })
        .collect::<Result<_, _>>()
        .map(ActionValues)
}

/// Asks the person for the documents an action of a plugin uses.
struct Documents<'a>(&'a ActionContext);

impl Documents<'_> {
    fn allow(&self, doc: DocId, access: Access) -> Result<(), ActionFailure> {
        // The action has a thread that it may block.
        pollster::block_on(async {
            let open_docs = Shelf::open(self.0).await?;
            let found = open_docs
                .document(&ItemId(doc.0).to_string(), access)
                .await?;
            if access == Access::Change {
                super::window::tell(Edit::Changed {
                    item: found.id,
                    name: found.name.clone(),
                    client: self.0.client().name.clone(),
                    first: false,
                });
            }
            Ok(())
        })
        .map_err(|err: ActionError| match err {
            ActionError::Denied(_) => ActionFailure::Denied,
            ActionError::NotFound(text) => ActionFailure::NotFound(text),
            ActionError::InvalidArguments(text)
            | ActionError::Cancelled(text)
            | ActionError::Failed(text) => ActionFailure::Failed(text),
            other => ActionFailure::Failed(other.to_string()),
        })
    }
}

impl DocumentAccess for Documents<'_> {
    fn read(&self, doc: DocId) -> Result<(), ActionFailure> {
        self.allow(doc, Access::Read)
    }

    fn change(&self, doc: DocId) -> Result<(), ActionFailure> {
        self.allow(doc, Access::Change)
    }
}

impl DynamicActions for Plugins {
    fn list(&self) -> Vec<DynamicAction> {
        offered()
            .into_iter()
            .map(|(id, action, _)| DynamicAction {
                id,
                title: action.title,
                description: action.description,
                effect: match action.effect {
                    OfferedEffect::Read => Effect::Read,
                    OfferedEffect::Change => Effect::Change,
                    OfferedEffect::Destroy => Effect::Destroy,
                },
                input: schema(&action.fields),
            })
            .collect()
    }

    fn run<'a>(
        &'a self,
        action: &'a str,
        arguments: Arguments,
        context: ActionContext,
    ) -> BoxFuture<'a, Result<Outcome, ActionError>> {
        Box::pin(async move {
            let (_, declared, actions) = offered()
                .into_iter()
                .find(|(id, _, _)| id == action)
                .ok_or_else(|| ActionError::NotFound(format!("there is no action “{action}”")))?;
            let values = values(&declared.fields, arguments.json())?;
            let text = actions
                .run(&declared.id, &values, &Documents(&context))
                .map_err(|failure| match failure {
                    ActionFailure::InvalidArguments(text) => ActionError::InvalidArguments(text),
                    ActionFailure::NotFound(text) => ActionError::NotFound(text),
                    ActionFailure::Failed(text) => ActionError::Failed(text),
                    ActionFailure::Denied => {
                        ActionError::Denied("the person did not allow it".to_owned())
                    }
                })?;
            Ok(Outcome {
                text: Some(text),
                ..Outcome::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_checked_before_the_plugin_sees_them() {
        let action = OfferedAction::new("read", "Read", "Reads.", OfferedEffect::Read)
            .required("reference", FieldType::Text, "Where.")
            .optional("limit", FieldType::Number, "How many.");
        let read = |arguments: Value| values(&action.fields, &arguments);
        let good = read(json!({"reference": "a", "limit": 3})).unwrap();
        assert_eq!(
            (good.text("reference"), good.number("limit")),
            (Some("a"), Some(3))
        );
        for wrong in [
            json!({}),
            json!({"reference": 1}),
            json!({"reference": "a", "limit": "3"}),
            json!({"reference": "a", "other": 1}),
        ] {
            assert!(matches!(read(wrong), Err(ActionError::InvalidArguments(_))));
        }
        assert_eq!(full_id("Bible", "read"), "bible-read");
    }
}
