//! The plugins that ship with NotIn Plus and live in the shell: Lienzo,
//! PDF and Colección. Nota and Biblia ship from their own crates.

pub mod canvas;
pub mod collection;
pub mod pdf;

use std::sync::{Arc, OnceLock};

use notin_i18n::tr;
use notin_plugin::info::PluginInfo;
use notin_plugin::plugin::{Plugin, Registrar};

use crate::plugins::faces::{CanvasFace, CollectionFace, PdfFace};

static CANVAS: OnceLock<Arc<canvas::CanvasKind>> = OnceLock::new();
static PDF: OnceLock<Arc<pdf::PdfKind>> = OnceLock::new();

/// The canvas kind, for the shell code that writes its summaries.
#[must_use]
#[sismo::function("plugins::builtin_canvas_kind")]
pub fn canvas_kind() -> Arc<canvas::CanvasKind> {
    Arc::clone(CANVAS.get_or_init(Arc::default))
}

/// The PDF kind, for import and text extraction.
#[must_use]
#[sismo::function("plugins::builtin_pdf_kind")]
pub fn pdf_kind() -> Arc<pdf::PdfKind> {
    Arc::clone(PDF.get_or_init(Arc::default))
}

/// Canvas: ink canvases, scratch canvases and notebooks.
#[derive(Debug, Default)]
pub struct CanvasPlugin;

impl Plugin for CanvasPlugin {
    fn info(&self) -> PluginInfo {
        PluginInfo::new("io.notein.canvas", tr!("plugins-canvas-name"))
            .description(tr!("plugins-canvas-description"))
    }

    fn register(&self, registrar: &mut Registrar) {
        let kind = registrar.kind(canvas_kind());
        registrar.face(CanvasFace, kind);
    }
}

/// PDF: import a PDF and write on its pages.
#[derive(Debug, Default)]
pub struct PdfPlugin;

impl Plugin for PdfPlugin {
    fn info(&self) -> PluginInfo {
        PluginInfo::new("io.notein.pdf", "PDF").description(tr!("plugins-pdf-description"))
    }

    fn register(&self, registrar: &mut Registrar) {
        let kind = registrar.kind(pdf_kind());
        registrar.face(PdfFace, kind);
    }
}

/// Collections: pieces of other documents kept together.
#[derive(Debug, Default)]
pub struct CollectionPlugin;

impl Plugin for CollectionPlugin {
    fn info(&self) -> PluginInfo {
        PluginInfo::new(crate::collections::KIND, tr!("collections-plugin-name"))
            .description(tr!("collections-plugin-description"))
    }

    fn register(&self, registrar: &mut Registrar) {
        let kind = registrar.kind(Arc::new(collection::CollectionKind::default()));
        registrar.face(CollectionFace, kind);
    }
}
