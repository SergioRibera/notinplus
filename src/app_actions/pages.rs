//! Looking at canvases and PDFs.

use istmo_app_actions::{Access, ActionError, Reply};

use super::access::Shelf;
use super::documents::{export_as, named_files};
use super::{PageText, Pages, ViewPages};
use crate::doc::Doc;
use crate::library::{Item, bodies};
use crate::plugins::builtin::{canvas, pdf};

/// Most pages in one run.
const MOST: u32 = 10;

pub(super) async fn view(
    shelf: &Shelf<'_>,
    input: &ViewPages,
) -> Result<Reply<Pages>, ActionError> {
    let item = shelf.document(&input.document, Access::Read).await?;
    let first = input.page.unwrap_or(1).max(1);
    let count = input.count.unwrap_or(1).clamp(1, MOST);
    let (page_count, pages, options) = if item.kind.is(canvas::KIND) {
        let page = PageText {
            page: 1,
            text: canvas_text(item),
        };
        (1, vec![page], vec![("scale", "1".to_owned())])
    } else if item.kind.is(pdf::KIND) {
        let (page_count, pages) = pdf_text(item, first, count)?;
        let last = first.saturating_add(count - 1).min(page_count);
        (
            page_count,
            pages,
            vec![("pages", format!("{first}-{last}"))],
        )
    } else {
        return Err(ActionError::InvalidArguments(
            "that document has no pages; read-note and export work with the others".to_owned(),
        ));
    };
    if pages.is_empty() || first > page_count {
        return Err(ActionError::InvalidArguments(format!(
            "it has {page_count} pages"
        )));
    }
    let reply = Reply::from(Pages {
        name: item.name.clone(),
        page_count,
        pages,
    });
    if input.pictures == Some(true) {
        shelf.context().check()?;
        let pictures = named_files(item, export_as(item, Some("png"), &options)?)?;
        Ok(pictures.into_iter().fold(reply, Reply::with_file))
    } else {
        Ok(reply)
    }
}

/// The text boxes of a canvas, layer by layer.
fn canvas_text(item: &Item) -> String {
    let doc = bodies::read_doc_bytes(item.id).and_then(|bytes| Doc::from_snapshot(&bytes).ok());
    doc.iter()
        .flat_map(|doc| &doc.layers)
        .filter(|layer| layer.visible)
        .flat_map(|layer| &layer.texts)
        .filter(|text| !text.is_blank())
        .map(|text| text.markdown.trim())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// How many pages the PDF has, and the text of `count` from `first`.
pub(super) fn pdf_text(
    item: &Item,
    first: u32,
    count: u32,
) -> Result<(u32, Vec<PageText>), ActionError> {
    let unreadable = || ActionError::Failed("the PDF of this document cannot be read".to_owned());
    let bytes = bodies::read_pdf(item.id).map_err(|_| unreadable())?;
    let pdf = freya_pdf::PdfDocument::open_bytes(bytes).map_err(|_| unreadable())?;
    let page_count = u32::try_from(pdf.page_count()).unwrap_or(u32::MAX);
    let pages = (first..=page_count)
        .take(count as usize)
        .map(|page| PageText {
            page,
            text: pdf.extract_page_text(page as usize - 1).unwrap_or_default(),
        })
        .collect();
    Ok((page_count, pages))
}
