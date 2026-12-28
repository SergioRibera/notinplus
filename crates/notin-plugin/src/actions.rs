//! What a plugin lets other programs do: launchers, scripts and
//! assistants that the person allowed, with the app's window open or not.
//!
//! A plugin hands its [`PluginActions`] to
//! [`HostServices::offer_actions`](crate::services::HostServices::offer_actions)
//! when it is installed. The person decides who may use them; the plugin
//! only says what each one does and does it.

use crate::doc::DocId;

/// What an action may do to what the person has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferedEffect {
    /// Changes nothing.
    Read,
    /// Can be undone, or only adds.
    Change,
    /// May lose something, or cannot be undone. The person is asked each
    /// time.
    Destroy,
}

/// The type of an [`ActionField`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Text,
    /// A whole number.
    Number,
    Switch,
}

/// One argument of an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionField {
    /// In `snake_case`.
    pub name: String,
    /// What to put in it, in English, with an example when it helps.
    pub description: String,
    pub kind: FieldType,
    pub required: bool,
}

/// An action other programs may run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedAction {
    /// Lowercase letters, digits and `-`. The shell puts the plugin's id in
    /// front, and leaves out one longer than 40 with it.
    pub id: String,
    /// Shown to the person, in the interface language.
    pub title: String,
    /// What it does and what it gives back, in English: programs choose by
    /// it.
    pub description: String,
    pub effect: OfferedEffect,
    pub fields: Vec<ActionField>,
}

impl OfferedAction {
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        effect: OfferedEffect,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            effect,
            fields: Vec::new(),
        }
    }

    /// Adds an argument that must be given.
    #[must_use]
    pub fn required(self, name: &str, kind: FieldType, description: &str) -> Self {
        self.field(name, kind, description, true)
    }

    /// Adds an argument that may be left out.
    #[must_use]
    pub fn optional(self, name: &str, kind: FieldType, description: &str) -> Self {
        self.field(name, kind, description, false)
    }

    fn field(mut self, name: &str, kind: FieldType, description: &str, required: bool) -> Self {
        self.fields.push(ActionField {
            name: name.to_owned(),
            description: description.to_owned(),
            kind,
            required,
        });
        self
    }
}

/// The value of one argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    Number(i64),
    Switch(bool),
}

/// The arguments of one run, of the types the action declares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionValues(pub Vec<(String, FieldValue)>);

impl ActionValues {
    fn get(&self, name: &str) -> Option<&FieldValue> {
        self.0
            .iter()
            .find_map(|(held, value)| (held == name).then_some(value))
    }

    #[must_use]
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            FieldValue::Text(text) => Some(text),
            FieldValue::Number(_) | FieldValue::Switch(_) => None,
        }
    }

    #[must_use]
    pub fn number(&self, name: &str) -> Option<i64> {
        match self.get(name)? {
            FieldValue::Number(number) => Some(*number),
            FieldValue::Text(_) | FieldValue::Switch(_) => None,
        }
    }

    #[must_use]
    pub fn switch(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            FieldValue::Switch(on) => Some(*on),
            FieldValue::Text(_) | FieldValue::Number(_) => None,
        }
    }
}

/// Why an action did not do it. The text is for the program that ran it,
/// in English.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionFailure {
    InvalidArguments(String),
    NotFound(String),
    /// The person did not allow it.
    Denied,
    Failed(String),
}

impl std::fmt::Display for ActionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArguments(text) | Self::NotFound(text) | Self::Failed(text) => {
                f.write_str(text)
            }
            Self::Denied => f.write_str("the person did not allow it"),
        }
    }
}

impl std::error::Error for ActionFailure {}

/// Which documents the program that runs an action may use.
///
/// An action must ask here before it reads or changes a document, even one
/// that is open: it asks the person when nothing says so yet, and waits for
/// them.
pub trait DocumentAccess {
    /// # Errors
    /// [`ActionFailure::Denied`] when they refuse, and
    /// [`ActionFailure::NotFound`] without such a document.
    fn read(&self, doc: DocId) -> Result<(), ActionFailure>;

    /// To change it, which includes reading it.
    ///
    /// # Errors
    /// The same as [`Self::read`].
    fn change(&self, doc: DocId) -> Result<(), ActionFailure>;
}

/// The actions of a plugin.
pub trait PluginActions: Send + Sync {
    /// Those there are now.
    fn list(&self) -> Vec<OfferedAction>;

    /// Runs `id` and gives its result as markdown. It has a thread of its
    /// own, so it may take its time; there may be no window.
    ///
    /// # Errors
    /// [`ActionFailure`], which the program gets.
    fn run(
        &self,
        id: &str,
        values: &ActionValues,
        documents: &dyn DocumentAccess,
    ) -> Result<String, ActionFailure>;
}
