//! What other programs may do with the library: launchers, scripts,
//! assistants and agents.
//!
//! [`NoteActions`] is the list. Its texts are what those programs read, in
//! the manifest made from this file. They arrive through
//! `istmo-app-actions`: over D-Bus, on the command line of the app, and from
//! the system of a phone.
//!
//! Nothing here belongs to the interface. The process that runs an action
//! has a window or not, and either way it goes through the same documents
//! the person edits, so other devices and open tabs see it as any edit.

mod access;
mod before;
mod documents;
mod note;
mod organize;
mod pages;
mod plugins;
mod search;
mod start;
mod switch;
pub(crate) mod window;

use istmo_app_actions::{ActionContext, ActionError, ActionFile, ActionValue, Reply, app_actions};
use notin_plugin::UserMessage;

use self::access::Shelf;
pub(crate) use self::before::{all as edited_by_apps, forget};
pub use self::start::Phone;
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
pub use self::start::{Serving, command, serve, serve_without_window};
pub(crate) use self::start::{forget_permissions, refresh};
pub(crate) use self::switch::Switches;

/// What to look for.
#[derive(ActionValue, Debug)]
pub struct Search {
    /// Words to find. Without them, the documents changed last.
    pub query: Option<String>,
    /// Most documents to return: 20 when it is not given, 100 at most.
    pub limit: Option<u32>,
}

/// A document of the library.
#[derive(ActionValue, Debug)]
pub struct FoundDocument {
    /// Its id, for the other actions.
    pub document: String,
    /// Its name.
    pub name: String,
    /// What it is: note, canvas, pdf, collection, or the id of the plugin it belongs to.
    pub kind: String,
    /// The folders it is in, from the outside in.
    pub folder: Option<String>,
    /// When it last changed, in seconds since 1970.
    pub changed: i64,
    /// Where the words were found in it.
    pub places: Vec<FoundPlace>,
}

/// A place in a document where the words were found.
#[derive(ActionValue, Debug)]
pub struct FoundPlace {
    /// Where it is: a heading, a page.
    pub title: String,
    /// The text around it.
    pub text: String,
}

/// What a search found.
#[derive(ActionValue, Debug)]
pub struct Found {
    /// The documents, best first.
    pub documents: Vec<FoundDocument>,
}

/// A folder of the library.
#[derive(ActionValue, Debug)]
pub struct FoundFolder {
    /// Its id, for the other actions.
    pub folder: String,
    /// Its name.
    pub name: String,
    /// The id of the folder it is in, unless it is in none.
    pub parent: Option<String>,
}

/// The folders of the library.
#[derive(ActionValue, Debug)]
pub struct Folders {
    /// Those the client may see.
    pub folders: Vec<FoundFolder>,
}

/// Which access is wanted.
#[derive(ActionValue, Debug)]
pub enum Wanted {
    /// To see it.
    Read,
    /// To see it and change it.
    Change,
}

/// What a client would like to use.
#[derive(ActionValue, Debug)]
pub struct RequestAccess {
    /// Words that the person's documents and folders may have, to offer those first.
    pub query: Option<String>,
    /// To read, when it is not given, or to change.
    pub access: Option<Wanted>,
}

/// Something the person gave.
#[derive(ActionValue, Debug)]
pub struct Given {
    /// document, folder or library.
    pub kind: String,
    /// The id of the document or of the folder.
    pub id: Option<String>,
    /// Its name.
    pub name: Option<String>,
}

/// What the person gave.
#[derive(ActionValue, Debug)]
pub struct AccessGiven {
    /// Each thing they chose.
    pub given: Vec<Given>,
}

/// One document.
#[derive(ActionValue, Debug)]
pub struct OneDocument {
    /// The id that search returns.
    pub document: String,
}

/// A note with its text.
#[derive(ActionValue, Debug)]
pub struct NoteText {
    /// Its id.
    pub document: String,
    /// Its name.
    pub name: String,
    /// Its text, as Markdown.
    pub markdown: String,
    /// Its tags.
    pub tags: Vec<String>,
}

/// A note to create.
#[derive(ActionValue, Debug)]
pub struct CreateNote {
    /// Its name.
    pub name: String,
    /// Its text, as Markdown.
    pub markdown: String,
    /// The id of the folder it goes in. Without it, none.
    pub folder: Option<String>,
}

/// A folder to create.
#[derive(ActionValue, Debug)]
pub struct CreateFolder {
    /// Its name.
    pub name: String,
    /// The id of the folder it goes in. Without it, none.
    pub parent: Option<String>,
}

/// Something that was created.
#[derive(ActionValue, Debug)]
pub struct Created {
    /// Its id, for the other actions.
    pub id: String,
}

/// Text for the end of a note.
#[derive(ActionValue, Debug)]
pub struct AppendToNote {
    /// The id of the note.
    pub document: String,
    /// What to add, as Markdown. It goes in a paragraph of its own.
    pub markdown: String,
}

/// A passage of a note to change.
#[derive(ActionValue, Debug)]
pub struct EditNote {
    /// The id of the note.
    pub document: String,
    /// The Markdown to replace, exactly as read-note returns it. It has to be in the note once.
    pub find: String,
    /// The Markdown that takes its place. Empty to remove it.
    pub replace: String,
}

/// A new name for a document.
#[derive(ActionValue, Debug)]
pub struct RenameDocument {
    /// The id of the document.
    pub document: String,
    /// Its new name.
    pub name: String,
}

/// Where a document goes.
#[derive(ActionValue, Debug)]
pub struct MoveDocument {
    /// The id of the document.
    pub document: String,
    /// The id of the folder it goes in. Without it, none.
    pub folder: Option<String>,
}

/// Tags for a document.
#[derive(ActionValue, Debug)]
pub struct TagDocument {
    /// The id of the document.
    pub document: String,
    /// Names of the tags to put. Those that do not exist are created.
    pub add: Option<Vec<String>>,
    /// Names of the tags to take off.
    pub remove: Option<Vec<String>>,
}

/// Two documents to link.
#[derive(ActionValue, Debug)]
pub struct LinkDocuments {
    /// The id of one.
    pub document: String,
    /// The id of the other.
    pub other: String,
}

/// Pages of a document to look at.
#[derive(ActionValue, Debug)]
pub struct ViewPages {
    /// The id of a canvas or a PDF.
    pub document: String,
    /// The first page, from 1. A canvas has only one.
    pub page: Option<u32>,
    /// How many pages: 1 when it is not given, 10 at most.
    pub count: Option<u32>,
    /// Whether to return pictures of them. Handwriting and drawings are only there.
    pub pictures: Option<bool>,
}

/// The text of one page.
#[derive(ActionValue, Debug)]
pub struct PageText {
    /// Its number, from 1.
    pub page: u32,
    /// What is typed in it.
    pub text: String,
}

/// Pages of a document.
#[derive(ActionValue, Debug)]
pub struct Pages {
    /// The name of the document.
    pub name: String,
    /// How many pages it has.
    pub page_count: u32,
    /// The ones that were asked for.
    pub pages: Vec<PageText>,
}

/// A format to export to.
#[derive(ActionValue, Debug)]
pub enum Format {
    /// Canvases and PDFs.
    Pdf,
    /// Canvases and PDFs, one picture for each page.
    Png,
    /// Notes and collections.
    Markdown,
}

/// A document to export.
#[derive(ActionValue, Debug)]
pub struct ExportDocument {
    /// The id of the document.
    pub document: String,
    /// The usual one of its kind, when it is not given.
    pub format: Option<Format>,
}

/// What a document was exported to.
#[derive(ActionValue, Debug)]
pub struct Exported {
    /// The names of the files that come with this.
    pub files: Vec<String>,
}

/// A file to bring in.
#[derive(ActionValue, Debug)]
pub struct ImportFile {
    /// A PDF, a Markdown file or a text file, with a name such as report.pdf.
    pub file: ActionFile,
    /// The id of the folder it goes in. Without it, none.
    pub folder: Option<String>,
}

/// Works with the notes, canvases, PDFs and collections of the person.
#[app_actions]
pub trait NoteActions {
    /// Finds documents by their name, their tags and their text, or lists the ones changed last. It only looks at what the person lets this client read, and says nothing about the rest: request-access asks them for more.
    #[action(
        title = "Search the library",
        title(es = "Buscar en la biblioteca"),
        effect = "read"
    )]
    async fn search(
        &self,
        input: Search,
        context: ActionContext,
    ) -> Result<Reply<Found>, ActionError>;

    /// Lists the folders that this client may read.
    #[action(
        title = "List the folders",
        title(es = "Ver las carpetas"),
        effect = "read"
    )]
    async fn list_folders(&self, context: ActionContext) -> Result<Folders, ActionError>;

    /// Asks the person which documents and folders this client may use. They choose, and their choice may be other than what was looked for. If they refuse, do not ask again.
    #[action(
        title = "Ask for documents",
        title(es = "Pedir documentos"),
        effect = "read"
    )]
    async fn request_access(
        &self,
        input: RequestAccess,
        context: ActionContext,
    ) -> Result<AccessGiven, ActionError>;

    /// Returns the text of a note, as Markdown. Links that start with notein:// point to other documents. Use view-pages for a canvas or a PDF.
    #[action(title = "Read a note", title(es = "Leer una nota"), effect = "read")]
    async fn read_note(
        &self,
        input: OneDocument,
        context: ActionContext,
    ) -> Result<NoteText, ActionError>;

    /// Creates a note. This client may read and change it from then on.
    #[action(
        title = "Create a note",
        title(es = "Crear una nota"),
        effect = "change"
    )]
    async fn create_note(
        &self,
        input: CreateNote,
        context: ActionContext,
    ) -> Result<Created, ActionError>;

    /// Adds text at the end of a note.
    #[action(
        title = "Add to a note",
        title(es = "Agregar a una nota"),
        effect = "change"
    )]
    async fn append_to_note(
        &self,
        input: AppendToNote,
        context: ActionContext,
    ) -> Result<(), ActionError>;

    /// Replaces one passage of a note. Read the note first. The person can go back to how it was.
    #[action(
        title = "Edit a note",
        title(es = "Editar una nota"),
        effect = "change"
    )]
    async fn edit_note(&self, input: EditNote, context: ActionContext) -> Result<(), ActionError>;

    /// Opens a document in the app, for the person to see.
    #[action(
        title = "Open a document",
        title(es = "Abrir un documento"),
        effect = "read",
        opens_app
    )]
    async fn open(&self, input: OneDocument, context: ActionContext) -> Result<(), ActionError>;

    /// Returns pages of a canvas or a PDF: the text typed in them and, when asked, pictures. Handwriting is not turned into text, so look at the pictures to read it.
    #[action(
        title = "Look at a canvas or a PDF",
        title(es = "Ver un lienzo o un PDF"),
        effect = "read"
    )]
    async fn view_pages(
        &self,
        input: ViewPages,
        context: ActionContext,
    ) -> Result<Reply<Pages>, ActionError>;

    /// Returns a document as a file that other apps open.
    #[action(
        title = "Export a document",
        title(es = "Exportar un documento"),
        effect = "read",
        files
    )]
    async fn export(
        &self,
        input: ExportDocument,
        context: ActionContext,
    ) -> Result<Reply<Exported>, ActionError>;

    /// Brings a file into the library as a new document. This client may read and change it from then on.
    #[action(
        title = "Import a file",
        title(es = "Importar un archivo"),
        effect = "change"
    )]
    async fn import(
        &self,
        input: ImportFile,
        context: ActionContext,
    ) -> Result<Created, ActionError>;

    /// Creates a folder. The person is asked before anything goes in it.
    #[action(
        title = "Create a folder",
        title(es = "Crear una carpeta"),
        effect = "change"
    )]
    async fn create_folder(
        &self,
        input: CreateFolder,
        context: ActionContext,
    ) -> Result<Created, ActionError>;

    /// Changes the name of a document.
    #[action(
        title = "Rename a document",
        title(es = "Cambiar el nombre de un documento"),
        effect = "change"
    )]
    async fn rename(
        &self,
        input: RenameDocument,
        context: ActionContext,
    ) -> Result<(), ActionError>;

    /// Moves a document to another folder. It does not move into or out of a shared folder.
    #[action(
        title = "Move a document",
        title(es = "Mover un documento"),
        effect = "change"
    )]
    async fn r#move(&self, input: MoveDocument, context: ActionContext) -> Result<(), ActionError>;

    /// Puts tags on a document and takes others off.
    #[action(
        title = "Tag a document",
        title(es = "Etiquetar un documento"),
        effect = "change"
    )]
    async fn tag(&self, input: TagDocument, context: ActionContext) -> Result<(), ActionError>;

    /// Links two documents, so that each shows the other as related.
    #[action(
        title = "Link two documents",
        title(es = "Vincular dos documentos"),
        effect = "change"
    )]
    async fn link(&self, input: LinkDocuments, context: ActionContext) -> Result<(), ActionError>;

    /// Moves a document to the trash, from which the person can bring it back. A shared document stays where it is.
    #[action(
        title = "Move a document to the trash",
        title(es = "Mover un documento a la papelera"),
        effect = "change"
    )]
    async fn trash(&self, input: OneDocument, context: ActionContext) -> Result<(), ActionError>;
}

/// [`NoteActions`] over the library of this device.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Library;

impl NoteActions for Library {
    async fn search(
        &self,
        input: Search,
        context: ActionContext,
    ) -> Result<Reply<Found>, ActionError> {
        let visible = Shelf::open(&context).await?;
        let found = search::run(&visible, &input);
        let reply = if visible.sees_everything() {
            Reply::from(found)
        } else {
            Reply::from(found).with_text(search::ONLY_WHAT_IT_MAY_SEE)
        };
        Ok(reply)
    }

    async fn list_folders(&self, context: ActionContext) -> Result<Folders, ActionError> {
        Ok(organize::folders(&Shelf::open(&context).await?))
    }

    async fn request_access(
        &self,
        input: RequestAccess,
        context: ActionContext,
    ) -> Result<AccessGiven, ActionError> {
        Shelf::open(&context).await?.request(&input).await
    }

    async fn read_note(
        &self,
        input: OneDocument,
        context: ActionContext,
    ) -> Result<NoteText, ActionError> {
        note::read(&Shelf::open(&context).await?, &input.document).await
    }

    async fn create_note(
        &self,
        input: CreateNote,
        context: ActionContext,
    ) -> Result<Created, ActionError> {
        note::create(&Shelf::open(&context).await?, input).await
    }

    async fn append_to_note(
        &self,
        input: AppendToNote,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        note::append(&Shelf::open(&context).await?, &input).await
    }

    async fn edit_note(&self, input: EditNote, context: ActionContext) -> Result<(), ActionError> {
        note::edit(&Shelf::open(&context).await?, &input).await
    }

    async fn open(&self, input: OneDocument, context: ActionContext) -> Result<(), ActionError> {
        documents::open(&Shelf::open(&context).await?, &input.document)
    }

    async fn view_pages(
        &self,
        input: ViewPages,
        context: ActionContext,
    ) -> Result<Reply<Pages>, ActionError> {
        pages::view(&Shelf::open(&context).await?, &input).await
    }

    async fn export(
        &self,
        input: ExportDocument,
        context: ActionContext,
    ) -> Result<Reply<Exported>, ActionError> {
        documents::export(&Shelf::open(&context).await?, &input).await
    }

    async fn import(
        &self,
        input: ImportFile,
        context: ActionContext,
    ) -> Result<Created, ActionError> {
        documents::import(&Shelf::open(&context).await?, input).await
    }

    async fn create_folder(
        &self,
        input: CreateFolder,
        context: ActionContext,
    ) -> Result<Created, ActionError> {
        organize::create_folder(&Shelf::open(&context).await?, &input).await
    }

    async fn rename(
        &self,
        input: RenameDocument,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        organize::rename(&Shelf::open(&context).await?, &input).await
    }

    async fn r#move(&self, input: MoveDocument, context: ActionContext) -> Result<(), ActionError> {
        organize::relocate(&Shelf::open(&context).await?, &input).await
    }

    async fn tag(&self, input: TagDocument, context: ActionContext) -> Result<(), ActionError> {
        organize::tag(&Shelf::open(&context).await?, &input).await
    }

    async fn link(&self, input: LinkDocuments, context: ActionContext) -> Result<(), ActionError> {
        organize::link(&Shelf::open(&context).await?, &input).await
    }

    async fn trash(&self, input: OneDocument, context: ActionContext) -> Result<(), ActionError> {
        organize::trash(&Shelf::open(&context).await?, &input.document).await
    }
}

/// A failure of the app, as a client reads it.
fn failed(error: &impl UserMessage) -> ActionError {
    ActionError::Failed(error.user_message())
}
