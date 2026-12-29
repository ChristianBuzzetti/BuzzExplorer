// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The wheel around the pointer while files are dragged: Shift opens it, and each further press
//! turns to its next page (what can be done with the files, where to copy or move them, what to
//! convert pictures to). Let go on a slice, that is done; let go in the middle, nothing is.
//!
//! Out past its edge it closes, so that dragging with Shift held still moves the files to the
//! folder they are let go on.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, DragMoveEvent, Modifiers, Pixels, Point, SharedString, WeakEntity,
    Window, canvas, div, point, prelude::*, svg,
};

use super::{DraggedFiles, DraggingOutside, Explorer, RightDrag, clear_drop_hover, finish_drop};
use crate::assets::Icon;
use crate::settings::SettingsStore;
use crate::shell::{KnownFolder, PlaceKind};
use crate::theme;

pub(crate) mod skin;

use skin::Look;

/// The wheel's radius and its middle's, at 100%.
const OUTER: f32 = 172.;
const INNER: f32 = 58.;
/// How far past its edge the pointer goes before it closes.
const LEAVES: f32 = 34.;
/// The pointer moved this far since it opened: from then on it points at a slice.
const POINTS: f32 = 8.;
/// At most so many slices on a page.
const MOST: usize = 8;

/// What a slice does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Deed {
    Zip,
    CopyPath,
    ExtractText,
    Shelf,
    Share,
    Properties,
    Terminal,
    Recycle,
    /// To this folder; whether moved.
    Send(PathBuf, bool),
    Convert(Format),
}

/// What pictures become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Png,
    Jpg,
    Webp,
    Bmp,
    /// The same kind, half as wide and high.
    Half,
}

#[derive(Clone)]
struct Slice {
    icon: Icon,
    label: SharedString,
    deed: Deed,
}

#[derive(Clone)]
struct Page {
    title: SharedString,
    slices: Vec<Slice>,
}

/// The wheel while it is open, and what is known between its presses.
#[derive(Default)]
struct Wheel {
    /// Shift was down as of the last change of the keys.
    shift: bool,
    /// It was closed in this drag by going past its edge: Shift still held doesn't open it again.
    closed: bool,
    open: Option<Open>,
}

impl gpui::Global for Wheel {}

struct Open {
    window: gpui::WindowId,
    source: WeakEntity<Explorer>,
    items: Arc<Vec<(PathBuf, bool)>>,
    /// Its middle, and where the pointer was.
    at: Point<Pixels>,
    from: Point<Pixels>,
    pages: Arc<Vec<Page>>,
    page: usize,
    over: Option<usize>,
}

/// The slice of `count` at `(x, y)` from the middle, in units of the wheel at 100%; the first is
/// at the top and they go clockwise.
fn slice_at(x: f32, y: f32, count: usize) -> Option<usize> {
    if count == 0 || x.hypot(y) < INNER {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "a few slices")]
    let each = TAU / count as f32;
    let turn = (y.atan2(x) + FRAC_PI_2 + each / 2.).rem_euclid(TAU);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "not negative, and less than the few slices there are"
    )]
    let slice = (turn / each) as usize;
    Some(slice.min(count - 1))
}

/// The angle of the middle of slice `ix` of `count`.
#[expect(clippy::cast_precision_loss, reason = "a few slices")]
fn angle(ix: usize, count: usize) -> f32 {
    TAU / count as f32 * ix as f32 - FRAC_PI_2
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

fn slice(icon: Icon, label: impl Into<SharedString>, deed: Deed) -> Slice {
    Slice {
        icon,
        label: label.into(),
        deed,
    }
}

/// What can be done with `items`, dragged from `source`.
fn pages(source: &Explorer, items: &[(PathBuf, bool)], cx: &App) -> Vec<Page> {
    let text = |key: std::borrow::Cow<'static, str>| SharedString::from(key.into_owned());
    let mut actions = vec![
        slice(Icon::Zip, text(t!("wheel.zip")), Deed::Zip),
        slice(Icon::Copy, text(t!("menu.copy_path")), Deed::CopyPath),
        slice(Icon::Shelf, text(t!("menu.add_to_shelf")), Deed::Shelf),
        slice(Icon::Info, text(t!("menu.properties")), Deed::Properties),
        slice(Icon::Trash, text(t!("recycle.title")), Deed::Recycle),
    ];
    if matches!(items, [(_, true)]) {
        let terminal = slice(
            Icon::Terminal,
            text(t!("menu.open_terminal")),
            Deed::Terminal,
        );
        actions.push(terminal);
    }
    if crate::explorer::extract::has_text(items) {
        // Beside the path, the other thing to copy.
        let label = text(t!("menu.extract_text"));
        actions.insert(2, slice(Icon::TextCopy, label, Deed::ExtractText));
    }
    if cfg!(windows) && items.iter().all(|(_, folder)| !folder) {
        actions.push(slice(Icon::External, text(t!("props.share")), Deed::Share));
    }
    let mut found = vec![Page {
        title: text(t!("wheel.actions")),
        slices: actions,
    }];
    let folders = folders(source, cx);
    if !folders.is_empty() {
        for (title, moves) in [(t!("wheel.copy_to"), false), (t!("wheel.move_to"), true)] {
            let slices = folders
                .iter()
                .map(|(icon, name, path)| {
                    slice(*icon, name.clone(), Deed::Send(path.clone(), moves))
                })
                .collect();
            found.push(Page {
                title: text(title),
                slices,
            });
        }
    }
    if items
        .iter()
        .all(|(path, folder)| !folder && is_picture(path))
    {
        found.push(Page {
            title: text(t!("wheel.convert")),
            slices: formats(),
        });
    }
    found
}

fn formats() -> Vec<Slice> {
    let half = SharedString::from(t!("wheel.half").into_owned());
    [
        ("PNG", Format::Png),
        ("JPG", Format::Jpg),
        ("WebP", Format::Webp),
        ("BMP", Format::Bmp),
    ]
    .map(|(name, kind)| slice(Icon::Image, name, Deed::Convert(kind)))
    .into_iter()
    .chain([slice(Icon::Dimensions, half, Deed::Convert(Format::Half))])
    .collect()
}

/// Where files are sent to: the user's own folders, then the favorites.
fn folders(source: &Explorer, cx: &App) -> Vec<(Icon, SharedString, PathBuf)> {
    let own = [
        (KnownFolder::Desktop, Icon::KfDesktop),
        (KnownFolder::Downloads, Icon::KfDownload),
        (KnownFolder::Documents, Icon::KfDocuments),
        (KnownFolder::Pictures, Icon::KfPictures),
    ];
    let mut found: Vec<(Icon, SharedString, PathBuf)> = own
        .into_iter()
        .filter_map(|(kind, icon)| {
            let place = source
                .places
                .iter()
                .find(|p| p.kind == PlaceKind::Folder(kind))?;
            Some((icon, place.label.clone().into(), place.path.clone()))
        })
        .collect();
    let Some(store) = SettingsStore::try_global(cx) else {
        return found;
    };
    let settings = &store.read(cx).settings;
    let favorites = settings.favorites.iter().flatten().chain(&settings.pinned);
    for path in favorites {
        if found.len() == MOST {
            break;
        }
        let there = found.iter().any(|(_, _, known)| known == path)
            || source.places.iter().any(|place| place.path == *path);
        if !there && !settings.is_favorite_file(path) && !arke_core::path::is_unc(path) {
            let name = settings
                .favorite_name(path)
                .map_or_else(|| arke_core::path::shown_name(path), str::to_owned);
            found.push((Icon::Folder, name.into(), path.clone()));
        }
    }
    found
}

/// A drag of files began: the wheel may open in it.
pub(super) fn drag_began(cx: &mut App) {
    let shift = cx.try_global::<Wheel>().is_some_and(|wheel| wheel.shift);
    cx.set_global(Wheel {
        shift,
        ..Wheel::default()
    });
}

/// The wheel is open: what is under it takes no part in the drag.
pub(super) fn is_open(cx: &App) -> bool {
    cx.try_global::<Wheel>().is_some_and(|w| w.open.is_some())
}

/// What letting go now does, for the drag's card: empty over none of its slices, `None` when the
/// wheel isn't open.
pub(super) fn chosen(cx: &App) -> Option<SharedString> {
    let open = cx.try_global::<Wheel>()?.open.as_ref()?;
    let page = &open.pages[open.page];
    let Some(slice) = open.over.and_then(|ix| page.slices.get(ix)) else {
        return Some(SharedString::default());
    };
    Some(match &slice.deed {
        Deed::Send(..) | Deed::Convert(_) => {
            SharedString::from(format!("{}: {}", page.title, slice.label))
        }
        _ => slice.label.clone(),
    })
}

/// The keys held changed: a press of Shift during a drag opens the wheel, or turns its page.
pub(crate) fn keys_changed(modifiers: Modifiers, window: &mut Window, cx: &mut App) {
    let was = cx.try_global::<Wheel>().is_some_and(|wheel| wheel.shift);
    if was == modifiers.shift {
        return;
    }
    cx.default_global::<Wheel>().shift = modifiers.shift;
    if !modifiers.shift || !cx.has_active_drag() {
        return;
    }
    let wheel = cx.default_global::<Wheel>();
    if let Some(open) = &mut wheel.open {
        open.page = (open.page + 1) % open.pages.len();
        point_at(open, window.mouse_position());
        window.refresh();
    } else {
        // The next move opens it, which brings what is dragged.
        wheel.closed = false;
    }
}

/// The files `dragged` moved over the window.
fn moved(dragged: &DraggedFiles, window: &mut Window, cx: &mut App) {
    let at = window.mouse_position();
    let wheel = cx.default_global::<Wheel>();
    if let Some(open) = &mut wheel.open {
        let far = distance(open, at);
        if far.0.hypot(far.1) > OUTER + LEAVES {
            (wheel.open, wheel.closed) = (None, true);
            window.refresh();
        } else {
            let before = open.over;
            point_at(open, at);
            if open.over != before {
                window.refresh();
            }
        }
        return;
    }
    if !wheel.shift || wheel.closed {
        return;
    }
    if let Some(open) = opened(dragged, at, window, cx) {
        clear_drop_hover(cx);
        cx.default_global::<Wheel>().open = Some(open);
        window.refresh();
    }
}

fn opened(dragged: &DraggedFiles, at: Point<Pixels>, window: &Window, cx: &App) -> Option<Open> {
    if dragged.recycled.is_some()
        || cx.has_global::<RightDrag>()
        || cx.has_global::<DraggingOutside>()
        || !SettingsStore::try_global(cx).is_some_and(|s| s.read(cx).settings.drag_wheel)
    {
        return None;
    }
    let items = dragged.items(cx);
    let source = dragged.source.upgrade()?;
    if items.is_empty()
        || items
            .iter()
            .any(|(path, _)| arke_core::site::off_disk(path))
    {
        return None;
    }
    let pages = pages(source.read(cx), &items, cx);
    // Whole inside the window, where there is room.
    let radius = theme::scaled_px(OUTER) + theme::s_8();
    let view = window.viewport_size();
    let inside = |at: Pixels, side: Pixels| {
        if side > radius * 2. {
            at.clamp(radius, side - radius)
        } else {
            side / 2.
        }
    };
    Some(Open {
        window: window.window_handle().window_id(),
        source: dragged.source.clone(),
        items: Arc::new(items),
        at: point(inside(at.x, view.width), inside(at.y, view.height)),
        from: at,
        pages: Arc::new(pages),
        page: 0,
        over: None,
    })
}

/// How far `at` is from the wheel's middle, at 100%.
fn distance(open: &Open, at: Point<Pixels>) -> (f32, f32) {
    let unit = theme::scaled_px(1.);
    ((at.x - open.at.x) / unit, (at.y - open.at.y) / unit)
}

fn point_at(open: &mut Open, at: Point<Pixels>) {
    let unit = theme::scaled_px(1.);
    let (dx, dy) = ((at.x - open.from.x) / unit, (at.y - open.from.y) / unit);
    if open.over.is_none() && dx.hypot(dy) < POINTS {
        return;
    }
    let (x, y) = distance(open, at);
    open.over = slice_at(x, y, open.pages[open.page].slices.len());
}

/// The files are let go on the wheel.
fn let_go(window: &mut Window, cx: &mut App) {
    let Some(open) = cx.default_global::<Wheel>().open.take() else {
        return;
    };
    clear_drop_hover(cx);
    finish_drop(cx);
    window.refresh();
    let deed = open
        .over
        .map(|ix| open.pages[open.page].slices[ix].deed.clone());
    let (Some(deed), Some(source)) = (deed, open.source.upgrade()) else {
        return;
    };
    let items = open.items.as_ref().clone();
    source.update(cx, |e, cx| e.do_on_wheel(deed, items, window, cx));
}

impl Explorer {
    fn do_on_wheel(
        &mut self,
        deed: Deed,
        items: Vec<(PathBuf, bool)>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let paths = |items: Vec<(PathBuf, bool)>| -> Vec<PathBuf> {
            items.into_iter().map(|(path, _)| path).collect()
        };
        match deed {
            Deed::Zip => {
                if let Some(parent) = items[0].0.parent().map(Path::to_path_buf) {
                    self.compress_into(&items, parent, cx);
                }
            }
            Deed::CopyPath => self.copy_paths(&items, cx),
            Deed::ExtractText => self.extract_text(items, cx),
            Deed::Shelf => self.add_paths_to_shelf(items, cx),
            Deed::Share => self.share_files(&items, cx),
            Deed::Properties => self.open_properties(items, cx),
            Deed::Terminal => self.open_terminal(&items),
            Deed::Recycle => {
                self.delete_dropped(paths(items), true, window, cx);
            }
            Deed::Send(folder, moves) => self.transfer_paths(paths(items), folder, moves, cx),
            Deed::Convert(into) => self.convert_pictures(paths(items), into),
        }
        cx.notify();
    }

    /// Makes each of `pictures` anew beside itself, on a thread; the ones it can't are told.
    fn convert_pictures(&self, pictures: Vec<PathBuf>, into: Format) {
        let tx = self.events_tx.clone();
        crate::explorer::spawn_thread("convert-pictures", move || {
            for path in pictures {
                if let Err(error) = convert(&path, into) {
                    log::warn!("converting {}: {error}", path.display());
                    let name = arke_core::path::shown_name(&path);
                    let text = t!("wheel.convert_failed", name = name).into_owned();
                    // Ignored: the tab that asked is closed.
                    let _ = tx.send(crate::explorer::AppEvent::Notice(Err(text)));
                }
            }
        });
    }
}

/// Writes the picture at `path` as `into` beside it, under a name that is free. The picture itself
/// stays as it is.
fn convert(path: &Path, into: Format) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};

    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let own = reader.format();
    let mut decoder = reader.into_decoder()?;
    let turned = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turned);
    let (format, ext) = match into {
        Format::Png => (ImageFormat::Png, "png"),
        Format::Jpg => (ImageFormat::Jpeg, "jpg"),
        Format::Webp => (ImageFormat::WebP, "webp"),
        Format::Bmp => (ImageFormat::Bmp, "bmp"),
        Format::Half => {
            let (wide, high) = (picture.width() / 2, picture.height() / 2);
            picture = picture.resize_exact(
                wide.max(1),
                high.max(1),
                image::imageops::FilterType::Lanczos3,
            );
            match own {
                Some(ImageFormat::Jpeg) => (ImageFormat::Jpeg, "jpg"),
                Some(ImageFormat::WebP) => (ImageFormat::WebP, "webp"),
                Some(ImageFormat::Bmp) => (ImageFormat::Bmp, "bmp"),
                _ => (ImageFormat::Png, "png"),
            }
        }
    };
    let picture = match format {
        // Neither has every kind of pixel the others do.
        ImageFormat::Jpeg => over_white(&picture),
        _ => DynamicImage::ImageRgba8(picture.into_rgba8()),
    };
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, format)?;
    let folder = path.parent().ok_or("no folder")?;
    let stem = path.file_stem().ok_or("no name")?.to_string_lossy();
    // Another program may take the name in between: then the next one is tried.
    for _ in 0..8 {
        let name = arke_core::path::unique_file_name(&stem, ext, |name| folder.join(name).exists());
        let new = folder.join(name);
        match std::fs::File::create_new(&new) {
            Ok(mut file) => {
                std::io::Write::write_all(&mut file, bytes.get_ref())?;
                return Ok(new);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err("every name was taken".into())
}

/// `picture` on white where it is clear, for a kind of file that has no such thing.
fn over_white(picture: &image::DynamicImage) -> image::DynamicImage {
    let mut white =
        image::RgbaImage::from_pixel(picture.width(), picture.height(), image::Rgba([255; 4]));
    image::imageops::overlay(&mut white, &picture.to_rgba8(), 0, 0);
    image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(white).into_rgb8())
}

/// Watches the drag, and draws the wheel while it is open in this window.
pub(crate) fn render(window: &Window, cx: &App) -> Option<AnyElement> {
    // Out of the window the drag is Windows', which doesn't tell the wheel where it is.
    if !cx.has_active_drag() || cx.has_global::<DraggingOutside>() {
        return None;
    }
    let watch =
        div()
            .absolute()
            .inset_0()
            .on_drag_move(|e: &DragMoveEvent<DraggedFiles>, window, cx| {
                let dragged = e.drag(cx).clone();
                moved(&dragged, window, cx);
            });
    let open = cx
        .try_global::<Wheel>()
        .and_then(|wheel| wheel.open.as_ref())
        .filter(|open| open.window == window.window_handle().window_id());
    let Some(open) = open else {
        return Some(watch.into_any_element());
    };
    let side = Demo::side();
    let sight = Sight {
        page: &open.pages[open.page],
        turn: (open.page, open.pages.len()),
        over: open.over,
        look: SettingsStore::try_global(cx).map_or_else(
            || Look::of(&crate::settings::Settings::default()),
            |s| Look::of(&s.read(cx).settings),
        ),
    };
    Some(
        watch
            .id("drag-wheel")
            .debug_selector(|| "drag-wheel".to_owned())
            .occlude()
            .on_drop(|_: &DraggedFiles, window, cx| let_go(window, cx))
            .child(
                div()
                    .absolute()
                    .left(open.at.x - side / 2.)
                    .top(open.at.y - side / 2.)
                    .child(draw(&sight, side)),
            )
            .into_any_element(),
    )
}

/// What of a wheel is drawn.
struct Sight<'a> {
    page: &'a Page,
    /// Which page it is, of how many.
    turn: (usize, usize),
    over: Option<usize>,
    look: Look,
}

/// The wheel, `side` wide and high.
fn draw(sight: &Sight, side: Pixels) -> gpui::Div {
    let Sight {
        page, over, look, ..
    } = *sight;
    let count = page.slices.len();
    let inks = look.inks();
    let unit = side / (OUTER * 2.);
    // The words are as large as the wheel is.
    let part = unit / theme::scaled_px(1.);
    let place = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(side / 2. + unit * (x - w / 2.))
            .top(side / 2. + unit * (y - h / 2.))
            .w(unit * w)
            .h(unit * h)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
    };
    let labels = page.slices.iter().enumerate().map(|(ix, slice)| {
        let (angle, middle) = (angle(ix, count), f32::midpoint(OUTER, INNER));
        let (tone, icon_tone) = if over == Some(ix) {
            (inks.over, inks.over)
        } else {
            (inks.text, inks.icon)
        };
        place(middle * angle.cos(), middle * angle.sin(), 84., 60.)
            .debug_selector(move || format!("wheel-slice-{ix}"))
            .gap(theme::s_4())
            .text_color(tone)
            .child(
                svg()
                    .path(slice.icon.path())
                    .flex_none()
                    .size(unit * 20.)
                    .text_color(icon_tone),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(theme::fs_12() * part)
                    .line_clamp(2)
                    .child(slice.label.clone()),
            )
    });
    div()
        .relative()
        .size(side)
        .flex_none()
        .children(look.disc().map(|disc| {
            div()
                .absolute()
                .inset_0()
                .rounded(theme::R_FULL)
                .bg(disc)
                .shadow(theme::elev_menu())
        }))
        .child(slices(look, count, over))
        .children(labels)
        .child(
            place(0., 0., INNER * 2. - 6., INNER * 2. - 6.)
                .rounded(theme::R_FULL)
                .bg(inks.middle)
                .border_1()
                .border_color(inks.edge)
                .child(middle(sight, &inks, part)),
        )
}

fn slices(look: Look, count: usize, over: Option<usize>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| look.paint(bounds, count, over, window),
    )
    .absolute()
    .size_full()
}

/// The title of the page shown and, when there are more, how to reach them.
fn middle(sight: &Sight, inks: &skin::Inks, part: f32) -> impl IntoElement {
    let (at, pages) = sight.turn;
    let (title, dot) = (inks.title, inks.dot);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme::s_4())
        .text_center()
        .text_color(title)
        .child(
            div()
                .font_weight(theme::FW_STRONG)
                .text_size(theme::fs_13() * part)
                .child(sight.page.title.clone()),
        )
        .when(pages > 1, |d| {
            d.child(
                div()
                    .text_size(theme::fs_12() * part)
                    .text_color(theme::faded(title, 0.72))
                    .child(t!("wheel.more").into_owned()),
            )
            .child(
                div()
                    .flex()
                    .gap(theme::s_4())
                    .children((0..pages).map(|page| {
                        div()
                            .size(theme::scaled_px(5.))
                            .rounded(theme::R_FULL)
                            .bg(if page == at {
                                dot
                            } else {
                                theme::faded(title, 0.3)
                            })
                    })),
            )
        })
}

/// `look` in small: its slices, one of them under the pointer.
pub(crate) fn sample(look: Look, side: Pixels) -> impl IntoElement {
    let (unit, inks) = (side / (OUTER * 2.), look.inks());
    div()
        .relative()
        .size(side)
        .flex_none()
        .children(
            look.disc()
                .map(|disc| div().absolute().inset_0().rounded(theme::R_FULL).bg(disc)),
        )
        .child(slices(look, 6, Some(1)))
        .child(
            div()
                .absolute()
                .left(unit * (OUTER - INNER + 3.))
                .top(unit * (OUTER - INNER + 3.))
                .size(unit * (INNER * 2. - 6.))
                .rounded(theme::R_FULL)
                .bg(inks.middle)
                .border_1()
                .border_color(inks.edge),
        )
}

/// A wheel to try a look on, which does nothing.
#[derive(Default)]
pub(crate) struct Demo {
    page: usize,
    over: Option<usize>,
}

impl Demo {
    /// As wide and high as the one of a drag.
    pub(crate) fn side() -> Pixels {
        theme::scaled_px(OUTER * 2.)
    }

    fn pages() -> [Page; 2] {
        let text = |key: std::borrow::Cow<'static, str>| SharedString::from(key.into_owned());
        [
            Page {
                title: text(t!("wheel.actions")),
                slices: vec![
                    slice(Icon::Zip, text(t!("wheel.zip")), Deed::Zip),
                    slice(Icon::Copy, text(t!("menu.copy_path")), Deed::CopyPath),
                    slice(
                        Icon::TextCopy,
                        text(t!("menu.extract_text")),
                        Deed::ExtractText,
                    ),
                    slice(Icon::Shelf, text(t!("menu.add_to_shelf")), Deed::Shelf),
                    slice(Icon::Info, text(t!("menu.properties")), Deed::Properties),
                    slice(Icon::Trash, text(t!("recycle.title")), Deed::Recycle),
                    slice(Icon::External, text(t!("props.share")), Deed::Share),
                ],
            },
            Page {
                title: text(t!("wheel.convert")),
                slices: formats(),
            },
        ]
    }

    /// The pointer at `at` of it, `side` wide, or away from it. Whether that changes it.
    pub(crate) fn point(&mut self, at: Option<Point<Pixels>>, side: Pixels) -> bool {
        let unit = side / (OUTER * 2.);
        let count = Self::pages()[self.page].slices.len();
        let over = at.and_then(|at| {
            let (x, y) = ((at.x - side / 2.) / unit, (at.y - side / 2.) / unit);
            slice_at(x, y, count).filter(|_| x.hypot(y) <= OUTER)
        });
        std::mem::replace(&mut self.over, over) != over
    }

    pub(crate) fn turn(&mut self) {
        (self.page, self.over) = ((self.page + 1) % 2, None);
    }

    pub(crate) fn draw(&self, look: Look, side: Pixels) -> impl IntoElement + use<> {
        let pages = Self::pages();
        draw(
            &Sight {
                page: &pages[self.page],
                turn: (self.page, pages.len()),
                over: self.over,
                look,
            },
            side,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_go_clockwise_from_the_top() {
        assert_eq!(slice_at(0., -100., 4), Some(0));
        assert_eq!(slice_at(100., 0., 4), Some(1));
        assert_eq!(slice_at(0., 100., 4), Some(2));
        assert_eq!(slice_at(-100., 0., 4), Some(3));
        assert_eq!(slice_at(-10., -100., 4), Some(0), "to its left too");
        assert_eq!(slice_at(5., 5., 4), None, "the middle");
        for count in 1..=MOST {
            for ix in 0..count {
                let at = angle(ix, count);
                assert_eq!(
                    slice_at(100. * at.cos(), 100. * at.sin(), count),
                    Some(ix),
                    "{ix} of {count}"
                );
            }
        }
    }

    /// A picture is made anew beside itself, never over another file.
    #[test]
    fn a_picture_becomes_another_kind_beside_itself() {
        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("sun.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([0, 0, 0, 0]))
            .save(&own)
            .unwrap();
        let jpg = convert(&own, Format::Jpg).unwrap();
        assert_eq!(jpg, folder.path().join("sun.jpg"));
        let white = image::open(&jpg).unwrap().into_rgb8();
        assert!(white.get_pixel(3, 3).0.iter().all(|c| *c > 250), "on white");
        let again = convert(&own, Format::Jpg).unwrap();
        assert_eq!(again, folder.path().join("sun (2).jpg"));
        let half = convert(&own, Format::Half).unwrap();
        assert_eq!(half, folder.path().join("sun (2).png"));
        assert_eq!(image::image_dimensions(&half).unwrap(), (4, 3));
        assert_eq!(image::image_dimensions(&own).unwrap(), (8, 6));
        std::fs::write(folder.path().join("bad.png"), b"no").unwrap();
        assert!(convert(&folder.path().join("bad.png"), Format::Webp).is_err());
    }
}
