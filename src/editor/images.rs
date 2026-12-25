//! Images in notes.
//!
//! An image added from the editor is decoded and encoded again, so only
//! its pixels survive (no EXIF, location, comments or anything a crafted
//! file could carry), then stored in the item's `assets/` folder and
//! linked with a relative path. That folder travels with the item when it
//! is exported. Remote images go through the same cleaning into a cache.

use std::collections::HashMap;
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Cursor};
use std::path::{Component as PathPart, Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use freya_markdown_editor::prelude::{
    Decorator, EditorColors, ImageContext, ImagePicker, ImageRequest,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use notin_i18n::tr;
use notin_plugin::UserMessage;
use notin_ui_kit::{Toast, ToastTone, Toasts};

use crate::canvas::Board;
use crate::failure::NetFailureExt;

use crate::library::model::ItemId;

use crate::library::bodies::ASSETS_SUBDIR as ASSETS_DIR;

mod remote;
/// Longest side an image is stored at; bigger ones are scaled down.
const MAX_SIDE: u32 = 4096;
/// Largest file read or downloaded, before decoding.
const MAX_BYTES: u64 = 40 * 1024 * 1024;
/// Most pixels an image may have to be decoded at all: a few bytes can
/// claim a raster of gigabytes, and the drawing side decodes it whole.
pub(crate) const MAX_PIXELS: u64 = if cfg!(any(target_os = "android", target_os = "ios")) {
    4096 * 4096
} else {
    8192 * 8192
};
/// Longest side an image is handed to the screen at; bigger ones are
/// scaled down first, so each one drawn holds a bounded raster.
const SHOWN_SIDE: u32 = if cfg!(any(target_os = "android", target_os = "ios")) {
    2048
} else {
    MAX_SIDE
};
/// Images kept decoded in memory, so remounting a note does not flash.
const CACHE_LIMIT: usize = 48;

#[derive(Debug)]
pub(crate) enum ImageError {
    Io(io::Error),
    Decode(image::ImageError),
    Download(reqwest::Error),
    TooLarge,
    /// The link points outside the item, or nowhere usable.
    Unsupported,
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "image file: {err}"),
            Self::Decode(err) => write!(f, "image decode: {err}"),
            Self::Download(err) => write!(f, "image download: {err}"),
            Self::TooLarge => f.write_str("image is too large"),
            Self::Unsupported => f.write_str("image link is not supported"),
        }
    }
}

impl std::error::Error for ImageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Decode(err) => Some(err),
            Self::Download(err) => Some(err),
            Self::TooLarge | Self::Unsupported => None,
        }
    }
}

impl UserMessage for ImageError {
    fn user_message(&self) -> String {
        match self {
            Self::Io(err) | Self::Decode(image::ImageError::IoError(err)) => err.user_message(),
            Self::Decode(_) => tr!("errors-image-unreadable"),
            Self::Download(err) => err.net_failure().user_message(),
            Self::TooLarge => tr!("errors-image-too-large"),
            Self::Unsupported => tr!("errors-image-unsupported"),
        }
    }
}

impl From<io::Error> for ImageError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<image::ImageError> for ImageError {
    fn from(err: image::ImageError) -> Self {
        Self::Decode(err)
    }
}

impl From<reqwest::Error> for ImageError {
    fn from(err: reqwest::Error) -> Self {
        Self::Download(err)
    }
}

/// Whether `bytes` are an image small enough to decode, judged from the
/// size its header claims.
pub(crate) fn decodable(bytes: &[u8]) -> bool {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .is_some_and(|(width, height)| within_pixels(width, height))
}

fn within_pixels(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

/// An image with nothing but its pixels, ready to store.
pub(crate) struct CleanImage {
    pub(crate) bytes: Vec<u8>,
    pub(crate) extension: &'static str,
    /// Size in pixels after capping.
    pub(crate) size: (u32, u32),
}

impl CleanImage {
    /// Decode `raw` (PNG, JPEG, WebP or the first frame of a GIF), turn it
    /// upright, cap its size and encode it again.
    #[sismo::function("images::clean")]
    pub(crate) fn from_raw(raw: &[u8]) -> Result<Self, ImageError> {
        Self::fit(raw, MAX_SIDE)
    }

    /// [`Self::from_raw`], scaled to `side` at most.
    fn fit(raw: &[u8], side: u32) -> Result<Self, ImageError> {
        sismo::counter!("images.raw_bytes", raw.len());
        let reader = ImageReader::new(Cursor::new(raw)).with_guessed_format()?;
        let format = reader.format();
        let mut image = {
            sismo::scope!("images::decode");
            let mut decoder = reader.into_decoder()?;
            let (width, height) = decoder.dimensions();
            if !within_pixels(width, height) {
                return Err(ImageError::TooLarge);
            }
            let orientation = decoder.orientation()?;
            let mut image = DynamicImage::from_decoder(decoder)?;
            image.apply_orientation(orientation);
            image
        };
        if image.width().max(image.height()) > side {
            sismo::scope!("images::resize");
            image = image.resize(side, side, image::imageops::FilterType::Lanczos3);
        }
        sismo::scope!("images::encode");
        let mut bytes = Vec::new();
        let photo = format == Some(ImageFormat::Jpeg) && !image.color().has_alpha();
        let extension = if photo {
            let encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut bytes), 90);
            image.to_rgb8().write_with_encoder(encoder)?;
            "jpg"
        } else {
            image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
            "png"
        };
        Ok(Self {
            bytes,
            extension,
            size: (image.width(), image.height()),
        })
    }

    /// File name derived from the content, so adding the same image twice
    /// stores it once.
    fn file_name(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.bytes.hash(&mut hasher);
        format!("{:016x}.{}", hasher.finish(), self.extension)
    }
}

/// Where an image link leads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    Remote(String),
}

/// Images of one library item: drawn from its folder and added to it.
#[derive(Clone, Debug)]
pub(crate) struct ItemImages {
    item: ItemId,
    root: PathBuf,
}

impl ItemImages {
    #[must_use]
    pub(crate) fn new(item: ItemId) -> Self {
        Self {
            item,
            root: crate::library::bodies::item_root(item),
        }
    }

    /// Only links inside the item are read from disk: a note someone
    /// shared must not show files of the device it is opened on.
    #[sismo::function("images::resolve")]
    fn resolve(&self, url: &str) -> Option<Source> {
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(Source::Remote(url.to_owned()));
        }
        let path = Path::new(url);
        path.components()
            .all(|part| matches!(part, PathPart::Normal(_)))
            .then(|| Source::File(self.root.join(path)))
    }

    /// Picker that stores chosen images in this item.
    #[must_use]
    pub(crate) fn picker(&self) -> ImagePicker {
        let images = self.clone();
        ImagePicker::new(move |controller, request| {
            let images = images.clone();
            spawn_in_window(async move {
                let added = images.pick_and_store(&tr!("editor-image-pick-title")).await;
                match added {
                    // The note closed while the picker was open: the image
                    // stays in the item, there is no editor to put it in.
                    Ok(Some(_)) if !controller.is_mounted() => {}
                    Ok(Some(stored)) => match request {
                        ImageRequest::Insert => controller.insert_image(&stored.url, ""),
                        ImageRequest::Replace(slot) => {
                            controller.set_image_url(slot, &stored.url);
                        }
                    },
                    Ok(None) => {}
                    Err(err) => report_add_failure(&err),
                }
            });
        })
    }

    /// Ask for an image and put it on `board`'s canvas, centred on what
    /// the pane shows.
    pub(crate) fn add_to_canvas(&self, board: Arc<Mutex<Board>>) {
        let images = self.clone();
        spawn_in_window(async move {
            match images.pick_and_store(&tr!("canvas-image-pick-title")).await {
                Ok(Some(stored)) => {
                    crate::canvas::lock(&board).add_image_at_view_center(&stored.name, stored.size);
                }
                Ok(None) => {}
                Err(err) => report_add_failure(&err),
            }
        });
    }

    /// Ask for a file, clean it off the UI thread and store it in the
    /// item. `None` when the person picked nothing.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    #[sismo::function("images::pick_and_store")]
    async fn pick_and_store(&self, title: &str) -> Result<Option<StoredImage>, ImageError> {
        let picked = crate::files::pick(
            title,
            &["png", "jpg", "jpeg", "webp", "gif"],
            &["image/png", "image/jpeg", "image/webp", "image/gif"],
        )
        .await;
        let picked = match picked {
            Ok(Some(picked)) => picked,
            Ok(None) => return Ok(None),
            Err(err) => {
                tracing::warn!("image picker: {err}");
                return Ok(None);
            }
        };
        self.store(picked.bytes).await.map(Some)
    }

    /// Bytes of the picture stored as `name`.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    #[sismo::function("images::read")]
    pub(crate) async fn read(&self, name: &str) -> Result<Vec<u8>, ImageError> {
        let Some(Source::File(path)) = self.resolve(&format!("{ASSETS_DIR}/{name}")) else {
            return Err(ImageError::Unsupported);
        };
        off_thread(move || Ok(std::fs::read(path)?)).await
    }

    /// Clean `raw` off the UI thread and store it in the item.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    #[sismo::function("images::store")]
    pub(crate) async fn store(&self, raw: Vec<u8>) -> Result<StoredImage, ImageError> {
        let root = self.root.clone();
        let stored = off_thread(move || {
            let clean = CleanImage::from_raw(&raw)?;
            let name = clean.file_name();
            let dir = root.join(ASSETS_DIR);
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(&name);
            if !path.exists() {
                let partial = dir.join(format!("{name}.tmp"));
                std::fs::write(&partial, &clean.bytes)?;
                std::fs::rename(&partial, &path)?;
            }
            Ok(StoredImage {
                url: format!("{ASSETS_DIR}/{name}"),
                name,
                size: clean.size,
            })
        })
        .await?;
        crate::sync::asset_added(self.item, &stored.name);
        Ok(stored)
    }
}

/// An image just stored in an item's `assets/` folder.
pub(crate) struct StoredImage {
    /// Link relative to the item, for markdown bodies.
    pub(crate) url: String,
    /// File name inside `assets/`.
    pub(crate) name: String,
    /// Size in pixels.
    pub(crate) size: (u32, u32),
}

pub(crate) fn report_add_failure(err: &ImageError) {
    tracing::warn!("adding an image: {err}");
    let text = tr!("errors-image-add", "reason" => err.user_message());
    Toasts::get().show(Toast::new(text).tone(ToastTone::Error));
}

/// Run `work` on its own thread and wait for it without blocking the UI.
#[allow(clippy::future_not_send, reason = "runs on the UI executor")]
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ImageError> + Send + 'static,
) -> Result<T, ImageError> {
    let (done, result) = flume::bounded(1);
    std::thread::Builder::new()
        .name("notein-image".to_owned())
        .spawn(move || {
            sismo::scope!("images::worker");
            let _ = done.send(work());
        })?;
    result
        .recv_async()
        .await
        .unwrap_or_else(|_| Err(ImageError::Unsupported))
}

impl Decorator for ItemImages {
    #[sismo::function("images::decorate")]
    fn render_image(&self, image: &ImageContext<'_>) -> Option<Element> {
        Some(
            NoteImage {
                item: self.item,
                source: self.resolve(image.url),
                name: if image.alt.is_empty() {
                    image.url.rsplit('/').next().unwrap_or(image.url).to_owned()
                } else {
                    image.alt.to_owned()
                },
                max_width: image.max_width,
                zoom: image.theme.zoom,
                colors: image.theme.colors.clone(),
            }
            .into_element(),
        )
    }
}

/// Pixels of a loaded image and their size.
#[derive(Clone, PartialEq)]
struct Loaded {
    key: u64,
    bytes: Bytes,
    width: u32,
    height: u32,
}

#[derive(Clone, PartialEq)]
enum Load {
    Loading,
    Ready(Rc<Loaded>),
    Failed,
}

thread_local! {
    static LOADED: std::cell::RefCell<HashMap<Source, Rc<Loaded>>> =
        std::cell::RefCell::new(HashMap::new());
}

/// Bytes of `source`, cleaned when they come from the network.
#[sismo::function("images::fetch")]
fn fetch(source: &Source) -> Result<Vec<u8>, ImageError> {
    match source {
        Source::File(path) => {
            sismo::scope!("images::read_file");
            if std::fs::metadata(path)?.len() > MAX_BYTES {
                return Err(ImageError::TooLarge);
            }
            Ok(std::fs::read(path)?)
        }
        Source::Remote(url) => {
            let mut hasher = DefaultHasher::new();
            url.hash(&mut hasher);
            let cached = crate::paths::cache_dir()
                .join("note-images")
                .join(format!("{:016x}", hasher.finish()));
            if let Ok(bytes) = std::fs::read(&cached) {
                sismo::instant!("images::disk_cache_hit");
                return Ok(bytes);
            }
            sismo::instant!("images::disk_cache_miss");
            let raw = {
                sismo::scope!("images::download");
                remote::download(url).inspect_err(|_| sismo::instant!("images::download_failed"))?
            };
            if raw.len() as u64 > MAX_BYTES {
                return Err(ImageError::TooLarge);
            }
            let clean = CleanImage::from_raw(&raw)?;
            if let Some(dir) = cached.parent() {
                std::fs::create_dir_all(dir)?;
            }
            {
                sismo::scope!("images::write_disk_cache");
                std::fs::write(&cached, &clean.bytes)?;
            }
            Ok(clean.bytes)
        }
    }
}

#[sismo::function("images::load")]
fn load(source: &Source) -> Result<Loaded, ImageError> {
    let bytes = fetch(source)?;
    sismo::counter!("images.bytes", bytes.len());
    let (width, height) = {
        sismo::scope!("images::dimensions");
        ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()?
            .into_dimensions()?
    };
    if !within_pixels(width, height) {
        return Err(ImageError::TooLarge);
    }
    let (bytes, width, height) = if width.max(height) > SHOWN_SIDE {
        let shown = CleanImage::fit(&bytes, SHOWN_SIDE)?;
        (shown.bytes, shown.size.0, shown.size.1)
    } else {
        (bytes, width, height)
    };
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    Ok(Loaded {
        key: hasher.finish(),
        bytes: Bytes::from(bytes),
        width,
        height,
    })
}

/// Pixels of `name` in `item`'s `assets/` folder, decoded as RGBA and no
/// longer on any side than images are shown at. Blocking: run it off the
/// UI thread.
///
/// # Errors
/// The file is missing, too big or not an image.
#[sismo::function("images::asset_rgba")]
pub(crate) fn asset_rgba(item: ItemId, name: &str) -> Result<image::RgbaImage, ImageError> {
    let source = ItemImages::new(item)
        .resolve(&format!("{ASSETS_DIR}/{name}"))
        .ok_or(ImageError::Unsupported)?;
    let loaded = load(&source)?;
    Ok(image::load_from_memory(&loaded.bytes)?.into_rgba8())
}

/// An image of a note, loading in the background.
#[derive(Clone, PartialEq)]
struct NoteImage {
    /// Whose files to wait for when the image is not here yet.
    item: ItemId,
    source: Option<Source>,
    name: String,
    max_width: f32,
    zoom: f32,
    colors: EditorColors,
}

impl NoteImage {
    /// Width it is drawn at, never wider than the text.
    fn width(&self, natural: f32) -> f32 {
        let room = if self.max_width > 0. {
            self.max_width
        } else {
            480. * self.zoom
        };
        (natural * self.zoom).min(room)
    }

    fn failed(&self) -> Element {
        let colors = &self.colors;
        rect()
            .padding((8. * self.zoom, 12. * self.zoom))
            .corner_radius(8. * self.zoom)
            .background(colors.code_background)
            .horizontal()
            .spacing(8. * self.zoom)
            .cross_align(Alignment::center())
            .child(
                SvgViewer::new(freya::icons::lucide::image_off())
                    .color(colors.muted)
                    .width(Size::px(16. * self.zoom))
                    .height(Size::px(16. * self.zoom)),
            )
            .child(
                rect()
                    .child(
                        label()
                            .font_size(13. * self.zoom)
                            .color(colors.text)
                            .max_lines(1)
                            .text(self.name.clone()),
                    )
                    .child(
                        label()
                            .font_size(11.5 * self.zoom)
                            .color(colors.muted)
                            .text(tr!("editor-image-failed")),
                    ),
            )
            .into_element()
    }
}

/// Load `source` in the background, through the in-memory cache. Keeps
/// retrying while more of `item`'s files arrive, since an image someone
/// just added may still be on its way.
#[sismo::function("images::use_loaded")]
fn use_loaded(item: ItemId, source: Option<Source>) -> State<Load> {
    let cached = source
        .as_ref()
        .and_then(|source| LOADED.with(|loaded| loaded.borrow().get(source).cloned()));
    let mut state = use_state(|| match (&source, cached) {
        (_, Some(loaded)) => {
            sismo::instant!("images::memory_cache_hit");
            Load::Ready(loaded)
        }
        (Some(_), None) => {
            sismo::instant!("images::memory_cache_miss");
            Load::Loading
        }
        (None, None) => {
            sismo::instant!("images::unresolved");
            Load::Failed
        }
    });
    use_hook(move || {
        let Some(source) = source else {
            return;
        };
        spawn(async move {
            let arrivals = crate::plugins::content::watch_assets(item);
            loop {
                if matches!(*state.peek(), Load::Ready(_)) {
                    return;
                }
                let wanted = source.clone();
                sismo::instant!("images::load_attempt");
                match off_thread(move || load(&wanted)).await {
                    Ok(loaded) => {
                        sismo::scope!("images::loaded");
                        let loaded = Rc::new(loaded);
                        LOADED.with(|cache| {
                            let mut cache = cache.borrow_mut();
                            if cache.len() >= CACHE_LIMIT {
                                cache.clear();
                            }
                            cache.insert(source, loaded.clone());
                        });
                        state.set(Load::Ready(loaded));
                        return;
                    }
                    Err(err) => {
                        sismo::instant!("images::load_failed");
                        tracing::warn!("{err}");
                        state.set(Load::Failed);
                    }
                }
                if arrivals.recv_async().await.is_err() {
                    return;
                }
            }
        });
    });
    state
}

impl Component for NoteImage {
    #[sismo::function("images::note_image_gate")]
    fn render(&self) -> impl IntoElement {
        let remote = match &self.source {
            Some(Source::Remote(url)) => Some(url.clone()),
            _ => None,
        };
        let revealed = use_state(|| remote.as_deref().is_none_or(remote::allowed));
        match remote {
            Some(url) if !*revealed.read() => self.blocked(url, revealed),
            _ => LoadingImage(self.clone()).into_element(),
        }
    }
}

impl NoteImage {
    /// A web image nobody agreed to load yet: its name, its host and
    /// the choice to load it.
    fn blocked(&self, url: String, mut revealed: State<bool>) -> Element {
        let colors = &self.colors;
        let host = remote::host(&url).unwrap_or_default();
        let once = url.clone();
        rect()
            .padding((8. * self.zoom, 12. * self.zoom))
            .corner_radius(8. * self.zoom)
            .background(colors.code_background)
            .spacing(8. * self.zoom)
            .child(
                rect()
                    .horizontal()
                    .spacing(8. * self.zoom)
                    .cross_align(Alignment::center())
                    .child(
                        SvgViewer::new(freya::icons::lucide::image())
                            .color(colors.muted)
                            .width(Size::px(16. * self.zoom))
                            .height(Size::px(16. * self.zoom)),
                    )
                    .child(
                        rect()
                            .child(
                                label()
                                    .font_size(13. * self.zoom)
                                    .color(colors.text)
                                    .max_lines(1)
                                    .text(self.name.clone()),
                            )
                            .child(
                                label()
                                    .font_size(11.5 * self.zoom)
                                    .color(colors.muted)
                                    .text(tr!("editor-image-remote", "host" => host.clone())),
                            ),
                    ),
            )
            .child(
                rect()
                    .horizontal()
                    .spacing(6. * self.zoom)
                    .child(
                        notin_ui_kit::Button::new(tr!("editor-image-remote-load"))
                            .small()
                            .on_press(move |_| {
                                remote::allow_once(&once);
                                revealed.set(true);
                            }),
                    )
                    .child(
                        notin_ui_kit::Button::new(
                            tr!("editor-image-remote-always", "host" => host),
                        )
                        .small()
                        .ghost()
                        .on_press(move |_| {
                            remote::allow_host(&url);
                            revealed.set(true);
                        }),
                    ),
            )
            .into_element()
    }
}

/// A note image the person may see: loads it and shows it.
#[derive(Clone, PartialEq)]
struct LoadingImage(NoteImage);

impl Component for LoadingImage {
    #[sismo::function("images::note_image")]
    fn render(&self) -> impl IntoElement {
        let image = &self.0;
        use_drop(|| sismo::instant!("images::note_image_drop"));
        let state = use_loaded(image.item, image.source.clone());

        match &*state.read() {
            Load::Ready(loaded) => {
                sismo::scope!("images::viewer");
                #[allow(clippy::cast_precision_loss, reason = "pixel sizes")]
                let (natural, ratio) = (
                    loaded.width as f32,
                    loaded.height as f32 / loaded.width.max(1) as f32,
                );
                let width = image.width(natural);
                rect()
                    .corner_radius(8. * image.zoom)
                    .overflow(Overflow::Clip)
                    .child(
                        ImageViewer::new((loaded.key, loaded.bytes.clone()))
                            .width(Size::px(width))
                            .height(Size::px(width * ratio)),
                    )
                    .into_element()
            }
            Load::Loading => rect()
                .width(Size::px(image.width(320.)))
                .height(Size::px(180. * image.zoom))
                .corner_radius(8. * image.zoom)
                .background(image.colors.code_background)
                .center()
                .child(
                    SvgViewer::new(freya::icons::lucide::image())
                        .color(image.colors.muted.with_a(120))
                        .width(Size::px(22. * image.zoom))
                        .height(Size::px(22. * image.zoom)),
                )
                .into_element(),
            Load::Failed => image.failed(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_inside_the_item_are_read() {
        let images = ItemImages {
            item: ItemId([1; 16]),
            root: PathBuf::from("/items/a"),
        };
        assert_eq!(
            images.resolve("assets/x.png"),
            Some(Source::File(PathBuf::from("/items/a/assets/x.png")))
        );
        assert_eq!(images.resolve("../b/doc.loro"), None);
        assert_eq!(images.resolve("/etc/passwd"), None);
        assert!(matches!(
            images.resolve("https://example.com/a.png"),
            Some(Source::Remote(_))
        ));
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = u32::MAX;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// A real PNG whose header claims `width` × `height`.
    fn claiming(width: u32, height: u32) -> Vec<u8> {
        let mut raw = Vec::new();
        DynamicImage::new_rgba8(1, 1)
            .write_to(&mut Cursor::new(&mut raw), ImageFormat::Png)
            .expect("encode");
        raw[16..20].copy_from_slice(&width.to_be_bytes());
        raw[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&raw[12..29]);
        raw[29..33].copy_from_slice(&crc.to_be_bytes());
        raw
    }

    #[test]
    fn an_image_claiming_too_many_pixels_is_never_decoded() {
        let bomb = claiming(60_000, 60_000);
        assert!(bomb.len() < 200);
        assert!(!decodable(&bomb));
        assert!(matches!(
            CleanImage::from_raw(&bomb),
            Err(ImageError::TooLarge)
        ));
        let dir = std::env::temp_dir().join(format!("notin-bomb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("bomb.png");
        std::fs::write(&path, &bomb).expect("write");
        assert!(matches!(
            load(&Source::File(path)),
            Err(ImageError::TooLarge)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(decodable(&claiming(1, 1)));
        assert!(!decodable(b"not an image"));
    }

    #[test]
    fn an_image_wider_than_the_screen_takes_is_scaled_before_drawing() {
        let mut raw = Vec::new();
        DynamicImage::new_rgba8(SHOWN_SIDE * 2, 3)
            .write_to(&mut Cursor::new(&mut raw), ImageFormat::Png)
            .expect("encode");
        let dir = std::env::temp_dir().join(format!("notin-wide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("wide.png");
        std::fs::write(&path, &raw).expect("write");
        let loaded = load(&Source::File(path)).expect("load");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.width, SHOWN_SIDE);
        let (width, _) = ImageReader::new(Cursor::new(&loaded.bytes[..]))
            .with_guessed_format()
            .expect("format")
            .into_dimensions()
            .expect("dimensions");
        assert_eq!(width, SHOWN_SIDE);
    }

    #[test]
    fn cleaning_drops_everything_but_pixels() {
        let mut raw = Vec::new();
        DynamicImage::new_rgba8(3, 2)
            .write_to(&mut Cursor::new(&mut raw), ImageFormat::Png)
            .expect("encode");
        // A text chunk before the end of the file.
        let body = b"tEXtnote\0hello";
        let mut chunk = u32::try_from(body.len() - 4)
            .expect("len")
            .to_be_bytes()
            .to_vec();
        chunk.extend_from_slice(body);
        chunk.extend_from_slice(&crc32(body).to_be_bytes());
        let end = raw.len() - 12;
        raw.splice(end..end, chunk);
        assert!(raw.windows(4).any(|window| window == b"tEXt"));
        let clean = CleanImage::from_raw(&raw).expect("clean");
        assert_eq!(clean.extension, "png");
        assert!(!clean.bytes.windows(4).any(|window| window == b"tEXt"));
    }
}
