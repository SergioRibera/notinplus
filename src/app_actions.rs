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
mod maps;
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

/// What of the map to read.
#[derive(ActionValue, Debug)]
pub struct ReadMap {
    /// The id of a collection, for all it holds, or of another document, for what it is joined to. Without it, every collection and line, but not the pieces.
    pub document: Option<String>,
}

/// One end of a line of the map.
#[derive(ActionValue, Debug)]
pub struct MapPlace {
    /// The id of the document.
    pub document: String,
    /// Its name.
    pub name: String,
    /// The topic of the collection, when the line is of one.
    pub topic: Option<String>,
}

/// Something kept in a collection.
#[derive(ActionValue, Debug)]
pub struct MapPiece {
    /// Its id, for remove-from-collection.
    pub piece: String,
    /// The topic it is under.
    pub topic: Option<String>,
    /// The start of its text, as it was when it was kept. The name of the document when it is kept whole.
    pub text: Option<String>,
    /// Where it is from, unless this client may not read that document.
    pub source: Option<String>,
    /// The id of the document it is from, when this client may read it.
    pub document: Option<String>,
    /// Why it was kept.
    pub note: Option<String>,
}

/// A collection of the map.
#[derive(ActionValue, Debug)]
pub struct MapCollection {
    /// Its id.
    pub document: String,
    /// Its name.
    pub name: String,
    /// The names of its topics.
    pub topics: Vec<String>,
    /// How many pieces it has.
    pub piece_count: u32,
    /// Its pieces, or those of the document that was asked for.
    pub pieces: Vec<MapPiece>,
}

/// A line between two collections or topics.
#[derive(ActionValue, Debug)]
pub struct MapRelation {
    /// Its id, for change-relation and unrelate.
    pub relation: String,
    /// Where it starts.
    pub from: MapPlace,
    /// Where it ends.
    pub to: MapPlace,
    /// What it says from its start to its end: used-in, basis-of, part-of, or the words of the person.
    pub phrase: Option<String>,
    /// Whether it has an arrow at its end.
    pub arrow: bool,
}

/// A line between two documents.
#[derive(ActionValue, Debug)]
pub struct MapLink {
    /// Where it starts.
    pub from: MapPlace,
    /// Where it ends.
    pub to: MapPlace,
    /// related: linked by hand, as link does. notebook: the end is a notebook of the start. mention: the start has a link to the end in its content.
    pub kind: String,
}

/// How documents and collections are joined.
#[derive(ActionValue, Debug)]
pub struct RelationMap {
    /// The collections.
    pub collections: Vec<MapCollection>,
    /// The lines between collections.
    pub relations: Vec<MapRelation>,
    /// The lines between documents.
    pub links: Vec<MapLink>,
}

/// A collection to create.
#[derive(ActionValue, Debug)]
pub struct CreateCollection {
    /// Its name.
    pub name: String,
    /// The names of its topics.
    pub topics: Option<Vec<String>>,
    /// The id of the folder it goes in. Without it, none.
    pub folder: Option<String>,
}

/// Topics for a collection.
#[derive(ActionValue, Debug)]
pub struct AddTopics {
    /// The id of the collection.
    pub collection: String,
    /// Their names. Those it has stay as they are.
    pub topics: Vec<String>,
}

/// Something to keep in a collection.
#[derive(ActionValue, Debug)]
pub struct AddToCollection {
    /// The id of the collection.
    pub collection: String,
    /// The id of the document to keep, whole unless the next ones say which part.
    pub document: String,
    /// The text of a heading of a note.
    pub heading: Option<String>,
    /// A page of a PDF, from 1.
    pub page: Option<u32>,
    /// Words to keep, exactly as read-note returns them, or as view-pages does for that page of a PDF. In a note they get highlighted.
    pub passage: Option<String>,
    /// The name of the topic it goes under. It is created when there is none.
    pub topic: Option<String>,
    /// Why it is worth keeping.
    pub note: Option<String>,
}

/// A highlight or bookmark in a document.
#[derive(ActionValue, Debug)]
pub struct MarkOfDocument {
    /// Its id, for add-marks-to-collection.
    pub mark: String,
    /// Where it is, such as the reference of a passage of the Bible.
    pub title: String,
    /// The text it is on, when its document tells it.
    pub text: Option<String>,
    /// What the person wrote about it, or its own text in documents that have no other.
    pub note: Option<String>,
    /// Its colour, as #rrggbb.
    pub color: Option<String>,
}

/// The marks of a document.
#[derive(ActionValue, Debug)]
pub struct Marks {
    /// The highlights and bookmarks, in the order of the document.
    pub marks: Vec<MarkOfDocument>,
}

/// Marks to keep in a collection.
#[derive(ActionValue, Debug)]
pub struct AddMarks {
    /// The id of the collection.
    pub collection: String,
    /// The id of the document the marks are in.
    pub document: String,
    /// The ids of the marks, from list-marks. At most 200.
    pub marks: Vec<String>,
    /// The name of the topic they go under. It is created when there is none.
    pub topic: Option<String>,
    /// Why they are worth keeping: the same for all of them.
    pub note: Option<String>,
}

/// Something to take out of a collection.
#[derive(ActionValue, Debug)]
pub struct RemoveFromCollection {
    /// The id of the collection.
    pub collection: String,
    /// The id of the piece, from read-map.
    pub piece: String,
}

/// A line to draw.
#[derive(ActionValue, Debug)]
pub struct Relate {
    /// The id of the collection it starts at.
    pub from: String,
    /// The name of one of its topics, to start there.
    pub from_topic: Option<String>,
    /// The id of the collection it ends at.
    pub to: String,
    /// The name of one of its topics, to end there.
    pub to_topic: Option<String>,
    /// What it says from start to end: used-in, basis-of, part-of, or a few words that read between the two names. Without it, only that they are related.
    pub phrase: Option<String>,
    /// Whether it has an arrow at its end. When it is not given, it does if it has a phrase.
    pub arrow: Option<bool>,
}

/// A line to change.
#[derive(ActionValue, Debug)]
pub struct ChangeRelation {
    /// The id of the relation, from read-map.
    pub relation: String,
    /// What it says now, as in relate. Empty to say only that they are related.
    pub phrase: Option<String>,
    /// Whether it has an arrow at its end.
    pub arrow: Option<bool>,
}

/// One relation.
#[derive(ActionValue, Debug)]
pub struct OneRelation {
    /// Its id, from read-map.
    pub relation: String,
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

    /// Returns how things are joined: the collections with their topics and pieces, the relations between them, and the links between documents. What this client may not read is left out.
    #[action(title = "Read the map", title(es = "Leer el mapa"), effect = "read")]
    async fn read_map(
        &self,
        input: ReadMap,
        context: ActionContext,
    ) -> Result<RelationMap, ActionError>;

    /// Creates a collection: a subject, with topics, that keeps documents and passages. This client may read and change it from then on.
    #[action(
        title = "Create a collection",
        title(es = "Crear una colección"),
        effect = "change"
    )]
    async fn create_collection(
        &self,
        input: CreateCollection,
        context: ActionContext,
    ) -> Result<Created, ActionError>;

    /// Adds topics to a collection.
    #[action(
        title = "Add topics to a collection",
        title(es = "Agregar temas a una colección"),
        effect = "change"
    )]
    async fn add_topics(&self, input: AddTopics, context: ActionContext)
    -> Result<(), ActionError>;

    /// Keeps a document, or a part of it, in a collection. Returns the id of the piece.
    #[action(
        title = "Add to a collection",
        title(es = "Agregar a una colección"),
        effect = "change"
    )]
    async fn add_to_collection(
        &self,
        input: AddToCollection,
        context: ActionContext,
    ) -> Result<Created, ActionError>;

    /// Lists the highlights and bookmarks of a document, such as those of a Bible, with what the person wrote about each.
    #[action(
        title = "List the marks of a document",
        title(es = "Ver los marcadores de un documento"),
        effect = "read"
    )]
    async fn list_marks(
        &self,
        input: OneDocument,
        context: ActionContext,
    ) -> Result<Marks, ActionError>;

    /// Keeps highlights and bookmarks of a document in a collection. Those it has under that topic stay, and get the note the person wrote on the mark when they have none.
    #[action(
        title = "Add marks to a collection",
        title(es = "Agregar marcadores a una colección"),
        effect = "change"
    )]
    async fn add_marks_to_collection(
        &self,
        input: AddMarks,
        context: ActionContext,
    ) -> Result<(), ActionError>;

    /// Takes a piece out of a collection. The document it is from stays as it is.
    #[action(
        title = "Take out of a collection",
        title(es = "Sacar de una colección"),
        effect = "change"
    )]
    async fn remove_from_collection(
        &self,
        input: RemoveFromCollection,
        context: ActionContext,
    ) -> Result<(), ActionError>;

    /// Draws a line on the map between two collections, or topics of two of them. Returns the id of the relation. Use link for documents of other kinds.
    #[action(
        title = "Relate two collections",
        title(es = "Relacionar dos colecciones"),
        effect = "change"
    )]
    async fn relate(&self, input: Relate, context: ActionContext) -> Result<Created, ActionError>;

    /// Changes what a relation says or its arrow. What is not given stays.
    #[action(
        title = "Change a relation",
        title(es = "Cambiar una relación"),
        effect = "change"
    )]
    async fn change_relation(
        &self,
        input: ChangeRelation,
        context: ActionContext,
    ) -> Result<(), ActionError>;

    /// Erases the line between two collections.
    #[action(
        title = "Erase a relation",
        title(es = "Borrar una relación"),
        effect = "change"
    )]
    async fn unrelate(&self, input: OneRelation, context: ActionContext)
    -> Result<(), ActionError>;

    /// Takes away the link that link made between two documents. Mentions in their text stay.
    #[action(
        title = "Unlink two documents",
        title(es = "Desvincular dos documentos"),
        effect = "change"
    )]
    async fn unlink(&self, input: LinkDocuments, context: ActionContext)
    -> Result<(), ActionError>;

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

    async fn read_map(
        &self,
        input: ReadMap,
        context: ActionContext,
    ) -> Result<RelationMap, ActionError> {
        maps::read(&Shelf::open(&context).await?, &input).await
    }

    async fn create_collection(
        &self,
        input: CreateCollection,
        context: ActionContext,
    ) -> Result<Created, ActionError> {
        maps::create(&Shelf::open(&context).await?, &input).await
    }

    async fn add_topics(
        &self,
        input: AddTopics,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::add_topics(&Shelf::open(&context).await?, &input).await
    }

    async fn add_to_collection(
        &self,
        input: AddToCollection,
        context: ActionContext,
    ) -> Result<Created, ActionError> {
        maps::add(&Shelf::open(&context).await?, &input).await
    }

    async fn list_marks(
        &self,
        input: OneDocument,
        context: ActionContext,
    ) -> Result<Marks, ActionError> {
        maps::marks(&Shelf::open(&context).await?, &input.document).await
    }

    async fn add_marks_to_collection(
        &self,
        input: AddMarks,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::add_marks(&Shelf::open(&context).await?, &input).await
    }

    async fn remove_from_collection(
        &self,
        input: RemoveFromCollection,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::remove(&Shelf::open(&context).await?, &input).await
    }

    async fn relate(&self, input: Relate, context: ActionContext) -> Result<Created, ActionError> {
        maps::relate(&Shelf::open(&context).await?, &input).await
    }

    async fn change_relation(
        &self,
        input: ChangeRelation,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::change_relation(&Shelf::open(&context).await?, &input).await
    }

    async fn unrelate(
        &self,
        input: OneRelation,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::unrelate(&Shelf::open(&context).await?, &input.relation).await
    }

    async fn unlink(
        &self,
        input: LinkDocuments,
        context: ActionContext,
    ) -> Result<(), ActionError> {
        maps::unlink(&Shelf::open(&context).await?, &input).await
    }

    async fn trash(&self, input: OneDocument, context: ActionContext) -> Result<(), ActionError> {
        organize::trash(&Shelf::open(&context).await?, &input.document).await
    }
}

/// A failure of the app, as a client reads it.
fn failed(error: &impl UserMessage) -> ActionError {
    ActionError::Failed(error.user_message())
}
