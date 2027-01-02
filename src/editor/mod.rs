//! The photo editor over the box with the photos: what it holds, its bars and
//! its keys. photo_editor.cpp, photo_editor_content.cpp and
//! photo_editor_controls.cpp of Telegram Desktop.

mod crop;
pub mod draw;
mod enhance;
mod film;
pub mod frame;
mod legend;
mod paint;
pub mod scene;
mod stickers;
mod things;
mod typing;
mod words;

pub use scene::{Edits, Scene};

use crate::{
    app::{hidden, keys},
    kit::{anim, backdrop, emoji, grab, icons::icon, lang::t, theme::c, tooltip::tip},
    media::{attach::{self, Attachment, Source, outgoing}, motion::opaque_bgra},
    people::face::{self, Photo, Whose},
    ui::{Rustgram, title_height, key_stop, menu_item, popup, step_focus},
};
use frame::{Drag, Pt, Rect, Turn, View};
use gpui::{
    Anchor, AnyElement, Bounds, Context, CursorStyle, Div, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage,
    Stateful, WeakEntity, Window, anchored, canvas, deferred, div, linear_color_stop, linear_gradient, point,
    prelude::*, px, size,
};
use image::{RgbImage, RgbaImage, imageops};
use paint::Brushes;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};
use stickers::Picker;
use things::Grip;
use typing::Typing;

/// photoEditorControlsBottomSkip and photoEditorControlsHeight
const SKIP: f32 = 20.;
const CONTROLS: f32 = 146.;
/// photoEditorControlsCenterSkip, photoEditorButtonBarHeight and Width
const BETWEEN: f32 = 6.;
const BAR: f32 = 48.;
const BAR_WIDTH: f32 = 422.;
/// Two lines of words over the photo of a profile, with the room around them
const ABOUT: f32 = 58.;
/// photoEditorBarAnimationDuration
const SWITCH: u64 = 100;
/// The layers with pictures: the photo and what is drawn on it
const PHOTO: usize = 0;
/// The part of the photo that is seen under the magnifying glass
const SHARP: usize = 1;
const ITEMS: usize = 2;

/// What was done to a photo, to which file, and the steps back from there
pub type Edited = (PathBuf, Edits, Scene);

/// What the window keeps of the editor
#[derive(Default)]
pub struct State {
    open: Option<Open>,
    ghost: RefCell<anim::Ghost<Open>>,
    /// The menu of a photo in the box
    offer: Option<(usize, Point<Pixels>)>,
    /// Where the keys went before the editor of a photo for a profile
    came: Option<FocusHandle>,
}

/// What the photo is for when it is one of a profile
struct Face {
    whose: Whose,
    /// What it means to set it
    about: String,
    /// How round it is seen: a part of its side
    round: f32,
}

/// The editor of a photo or of a film
#[derive(Clone)]
enum Open {
    Photo(Entity<Editor>),
    Film(Entity<film::Cutter>),
}

/// A part of the photo as a layer needs it: how large it is in the pixels of
/// the screen, and at which state of the scene
#[derive(Clone, Copy, PartialEq)]
struct Want {
    region: Rect,
    size: (u32, u32),
    version: u64,
    /// How much the photo is improved
    enhance: u8,
}

/// A picture that is made in the background. The one before it stays until
/// the next is ready.
#[derive(Default)]
struct Layer {
    has: Option<Want>,
    /// As it lies in the file
    picture: Option<RgbaImage>,
    /// And as the window shows it
    shown: Option<(Turn, Arc<RenderImage>)>,
    busy: bool,
}

/// What the mouse holds
enum Hold {
    Crop(Drag),
    /// A stroke, from a place in the window. A press that has not moved far
    /// enough does not draw.
    Stroke { from: Pt, path: Vec<Pt>, drags: bool },
    /// The photo under the magnifying glass
    Pan(Pt),
    /// The size of the brush
    Size,
    /// A thing on the photo, from a place in the window
    Thing { from: Pt, grip: Grip, drags: bool },
    /// The words that are typed, from the place where the mouse went down
    Words(usize),
    /// The field of colours, or the slider of the lightness under it
    Shade { area: Bounds<Pixels>, light: bool },
}

#[derive(Clone, Copy)]
enum Menu {
    Ratio,
    Color,
    Shapes,
    Stickers,
    Legend,
    Thing,
    Font,
}

impl Menu {
    /// The button that opens it
    fn button(self) -> &'static str {
        match self {
            Self::Ratio => "editor-ratio",
            Self::Color => "editor-more",
            Self::Shapes => "editor-shapes",
            Self::Stickers => "editor-stickers",
            Self::Legend => "editor-keys",
            Self::Thing | Self::Font => "",
        }
    }
}

pub struct Editor {
    owner: WeakEntity<Rustgram>,
    focus: FocusHandle,
    /// Which of the photos of the box it is, by its number: its place may
    /// change. And the file that the user gave
    which: u64,
    source: PathBuf,
    /// What had been done to the photo before
    before: Edits,
    photo: Option<Arc<RgbImage>>,
    /// A photo for a story: only that one is improved with the wheel (_storyPhoto).
    story: bool,
    face: Option<Face>,
    /// How much it is improved, the photo after that, and when it was changed
    enhance: u8,
    enhanced: Option<(u8, Arc<RgbImage>)>,
    enhancing: bool,
    enhanced_at: Option<Instant>,
    enhance_seen: anim::Run,
    size: Pt,
    /// The colours of a canvas that is larger than the photo
    fill: [Hsla; 2],
    /// The window behind the editor
    back: Option<Arc<RenderImage>>,
    paints: bool,
    switched: Option<Instant>,
    crop: Rect,
    turn: Turn,
    /// The entry of the menu of ratios that was chosen
    ratio: usize,
    scene: Scene,
    picker: Picker,
    /// The scene as it was when the painting began
    kept: Option<Scene>,
    view: Option<View>,
    /// The part of the window for the photo
    place: Rect,
    drawn_at: Instant,
    layers: [Layer; 3],
    brushes: Brushes,
    /// The colours are shown in place of the brushes.
    palette: bool,
    /// The colour that is being mixed
    shade: Hsla,
    /// The ring around the colour of the brush
    ring: Option<Arc<RenderImage>>,
    /// The mouse is over the size of the brush
    size_over: bool,
    size_open: anim::Run,
    size_at: anim::Run,
    /// The magnifying glass, and the point of the photo in the middle of it
    zoom: f32,
    pan: Pt,
    /// Strokes that the layer does not have yet, by the state it needs
    fresh: Vec<(u64, scene::Line)>,
    /// The shape that the next press draws
    armed: Option<scene::Shape>,
    /// The words that are typed now: those of the chosen thing
    typing: Option<Typing>,
    /// The lines of the canvas that a thing sticks to
    guides: [Option<f32>; 2],
    hold: Option<Hold>,
    cursor: CursorStyle,
    /// How much of the grid in the crop is seen
    grid: anim::Run,
    menu: Option<(Menu, Point<Pixels>)>,
    menu_ghost: anim::Ghost<(Menu, Point<Pixels>)>,
    /// Where the buttons that open menus are
    slots: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// The picture that goes into the box is being made.
    saving: bool,
    /// Every picture that is still read, or on its way, holds a copy: the photo
    /// is not done without them. A new one is for those that are not wanted.
    coming: Rc<()>,
}

impl Rustgram {
    /// Opens the editor for a photo of the box.
    pub fn editor_open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(photo) = self.photos.get(index).filter(|photo| !self.as_files && opens(photo)) else { return };
        if photo.film.is_some() {
            let film = photo.clone();
            return self.editor_open_film(&film, window, cx);
        }
        let (source, before, scene) = match &photo.edits {
            Some(edited) => (**edited).clone(),
            None => (photo.original.clone(), Edits::default(), Scene::default()),
        };
        let which = photo.number;
        let seen = hidden::handle(window).and_then(grab::grab);
        let (owner, brushes) = (cx.weak_entity(), Brushes::read(&self.layout.brushes).unwrap_or_default());
        let editor = cx.new(|cx| Editor::new(owner, which, source, before, scene, brushes, cx));
        editor.update(cx, |editor, cx| editor.load(seen, window, cx));
        window.focus(&editor.focus_handle(cx), cx);
        self.editor.open = Some(Open::Photo(editor));
        cx.notify();
    }

    /// Opens the editor for the photo of a new story, with what was done to it
    /// before.
    pub fn editor_open_story(
        &mut self,
        (source, before, scene): Edited,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seen = hidden::handle(window).and_then(grab::grab);
        let (owner, brushes) = (cx.weak_entity(), Brushes::read(&self.layout.brushes).unwrap_or_default());
        let editor = cx.new(|cx| Editor::new(owner, 0, source, before, scene, brushes, cx));
        editor.update(cx, |editor, cx| {
            editor.story = true;
            editor.load(seen, window, cx)
        });
        window.focus(&editor.focus_handle(cx), cx);
        self.editor.open = Some(Open::Photo(editor));
        cx.notify();
    }

    /// PrepareProfilePhoto: the editor for the photo of a profile, a square
    /// that is seen as a circle, or rounded for a group with topics. Its
    /// button sets the photo.
    pub fn editor_open_face(
        &mut self,
        source: PathBuf,
        (whose, about, forum): (Whose, String, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seen = hidden::handle(window).and_then(grab::grab);
        let (owner, brushes) = (cx.weak_entity(), Brushes::read(&self.layout.brushes).unwrap_or_default());
        let editor = cx.new(|cx| Editor::new(owner, 0, source, Edits::default(), Scene::default(), brushes, cx));
        editor.update(cx, |editor, cx| {
            // ForumUserpicRadiusMultiplier
            let round = if forum { 0.3 } else { 0.5 };
            (editor.face, editor.ratio) = (Some(Face { whose, about, round }), crop::SQUARE);
            editor.load(seen, window, cx)
        });
        // The photo may come after the lock or another account.
        let front = self.is_in_front();
        self.editor.came = window.focused(cx).filter(|_| front).or(Some(self.root_focus.clone()));
        if front {
            window.focus(&editor.focus_handle(cx), cx);
        }
        self.editor.open = Some(Open::Photo(editor));
        cx.notify();
    }

    /// The menu of a photo in the box, with "Edit Image" in it, or of a file
    /// that may be a voice message
    pub fn editor_offer(&mut self, index: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.editor.offer = Some((index, at));
        cx.notify();
    }

    pub fn editor_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (index, at) = self.editor.offer?;
        let (draw, voice) = (t("lng_context_draw"), t("lng_send_as_voice_message"));
        let photo = self.photos.get(index)?;
        let check = photo.spoken.is_some().then(|| icon("player_player_check", c("windowActiveTextFg"), scale));
        let check = check.map(|check| check.absolute().right(px(12.)).top(px(5.)));
        let entry = match photo.voice {
            true => menu_item("editor-voice", "menu_sound_enable", voice, scale).pr(px(40.)).children(check).on_click(cx.listener(move |this, _, _, cx| {
                this.editor.offer = None;
                this.mark_voice(index, cx);
            })),
            false if photo.film.is_some() => {
                let words = t("lng_context_edit_video");
                menu_item("editor-film", "menu_edit", words, scale).on_click(cx.listener(move |this, _, window, cx| {
                    this.editor.offer = None;
                    this.editor_open(index, window, cx);
                }))
            }
            false => menu_item("editor-draw", "menu_edit", draw, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.editor.offer = None;
                this.editor_open(index, window, cx);
            })),
        };
        let mut entries = vec![entry];
        if photo.film.is_some() && !photo.gif() && self.attach_covers() {
            let words = t("lng_context_edit_cover");
            entries.push(menu_item("editor-cover", "menu_edit", words, scale).on_click(cx.listener(move |this, _, _, cx| {
                this.editor.offer = None;
                this.attach_cover(index, cx);
                cx.notify();
            })));
            if photo.cover.is_some() {
                let words = t("lng_context_clear_cover");
                entries.push(menu_item("editor-uncover", "menu_cancel", words, scale).on_click(cx.listener(move |this, _, _, cx| {
                    this.editor.offer = None;
                    this.photos.iter_mut().skip(index).take(1).for_each(|photo| photo.cover = None);
                    cx.notify();
                })));
            }
        }
        Some(popup(at, entries, cx.listener(|this, _, _, cx| {
            this.editor.offer = None;
            cx.notify();
        })))
    }

    fn editor_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Open::Photo(editor)) = self.editor.open.take() {
            let brushes = editor.read(cx).brushes.line();
            if self.layout.brushes != brushes {
                self.layout.brushes = brushes;
                self.layout.save();
            }
        }
        let came = self.editor.came.take();
        // A photo may be done after the lock or another account has come.
        if self.is_in_front() {
            window.focus(&came.unwrap_or_else(|| self.caption.focus_handle(cx)), cx);
        }
        cx.notify();
    }

    /// Esc and the back button of the mouse, which come past the editor and its
    /// menu in the box. False when neither is open.
    pub fn editor_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editor.offer.take().is_some() {
            cx.notify();
            return true;
        }
        match self.editor.open.clone() {
            None => return false,
            Some(Open::Photo(editor)) => editor.update(cx, |editor, cx| editor.cancel(window, cx)),
            Some(Open::Film(film)) => film.update(cx, |film, cx| film.cancel(window, cx)),
        }
        true
    }

    /// The box is gone, and the editor goes with it.
    pub fn editor_forget(&mut self) {
        (self.editor.open, self.editor.offer, self.editor.came) = (None, None, None);
        self.editor.ghost.take();
    }

    /// Where the keys go while the editor is open
    pub fn editor_focus(&self, cx: &gpui::App) -> Option<FocusHandle> {
        self.editor.open.as_ref().map(|open| match open {
            Open::Photo(editor) => editor.focus_handle(cx),
            Open::Film(film) => film.focus_handle(cx),
        })
    }

    /// The editor over the box, also while it fades away
    pub fn editor_layer(&self) -> Option<AnyElement> {
        let gone = self.editor.ghost.borrow_mut().step(self.editor.open.as_ref(), Instant::now());
        let seen = gone.as_ref().map(|(_, seen)| *seen);
        let editor = self.editor.open.clone().or(gone.map(|(editor, _)| editor))?;
        let (id, editor) = match editor {
            Open::Photo(editor) => (("editor-in", editor.entity_id()), editor.into_any_element()),
            Open::Film(film) => (("editor-in", film.entity_id()), film.into_any_element()),
        };
        Some(anim::with_seen(seen, || {
            let again = canvas(
                move |_, window, _| {
                    if seen.is_some() {
                        window.request_animation_frame()
                    }
                },
                |_, _, _, _| {},
            );
            // The buttons of the window stay in reach.
            let layer = div().absolute().top(px(title_height())).left_0().right_0().bottom_0();
            let layer = layer.child(editor).child(again).children(anim::shield());
            anim::show(id, anim::QUICK, layer, |el, t| el.opacity(t)).into_any_element()
        }))
    }
}

/// A photo, and not a video or a file
pub fn can_edit(photo: &Attachment) -> bool {
    photo.film.is_none() && !photo.plain
}

/// What a click in the box opens in an editor
pub fn opens(photo: &Attachment) -> bool {
    can_edit(photo) || photo.film.is_some() && !photo.plain
}

/// The window behind the editor, out of focus
fn blurred(seen: Option<RgbaImage>) -> Option<Arc<RenderImage>> {
    let seen = seen?;
    // A quarter of the size: what is blurred has no small things.
    let small = imageops::thumbnail(&seen, seen.width() / 4 + 1, seen.height() / 4 + 1);
    Some(opaque_bgra(imageops::fast_blur(&small, 6.)))
}

/// The dark veil over the blurred window: half at night, more by day
fn behind(back: Option<Arc<RenderImage>>, whole: gpui::Size<Pixels>) -> impl IntoElement {
    let veil = gpui::black().opacity(if c("windowBg").l < 0.5 { 0.5 } else { 0.75 });
    let behind = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            if let Some(back) = back {
                let whole = Bounds::new(Point::default(), whole);
                let _ = window.paint_image(whole, whole, Default::default(), back, 0, false);
            }
            window.paint_quad(gpui::fill(area, veil));
        },
    );
    behind.absolute().size_full()
}

/// Closes the editor and maybe tells why.
fn leave(owner: WeakEntity<Rustgram>, tell: Option<&'static str>, window: &mut Window, cx: &mut gpui::App) {
    // Not from within: the window is drawing or handling this very editor.
    window.defer(cx, move |window, cx| {
        let _ = owner.update(cx, |app, cx| {
            app.editor_close(window, cx);
            if let Some(text) = tell {
                app.notify_user(text.into(), cx);
            }
        });
    });
}

/// The photo of a profile after the editor, as large as Telegram keeps it
fn cut(photo: &RgbImage, edits: &Edits) -> anyhow::Result<PathBuf> {
    let photo = draw::bake(photo, edits)?;
    attach::store(&imageops::resize(&photo, face::SIDE, face::SIDE, imageops::FilterType::CatmullRom), &outgoing())
}

/// What goes into the box after the editor
fn finished(photo: &RgbImage, source: PathBuf, edits: Edits, scene: Scene) -> anyhow::Result<Attachment> {
    let dir = outgoing();
    if edits.is_none() {
        return attach::prepare(&Source::File(source), &dir);
    }
    let ready = attach::prepare_picture(draw::bake(photo, &edits)?, &dir)?;
    Ok(Attachment { edits: Some(Arc::new((source, edits, scene))), ..ready })
}

fn bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(point(px(rect.x), px(rect.y)), size(px(rect.w), px(rect.h)))
}

fn at(point: Point<Pixels>) -> Pt {
    (point.x.as_f32(), point.y.as_f32())
}

/// The photo of a profile was stored for the editor alone: whatever the camera
/// has seen does not stay when nobody wants it.
impl Drop for Editor {
    fn drop(&mut self) {
        if self.face.is_some() {
            let _ = std::fs::remove_file(&self.source);
        }
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    fn new(
        owner: WeakEntity<Rustgram>,
        which: u64,
        source: PathBuf,
        before: Edits,
        scene: Scene,
        brushes: Brushes,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            owner,
            focus: cx.focus_handle(),
            which,
            source,
            photo: None,
            story: false,
            face: None,
            enhance: before.enhance,
            enhanced: None,
            enhancing: false,
            enhanced_at: None,
            enhance_seen: anim::Run::at(0.),
            size: (1., 1.),
            fill: [gpui::black(); 2],
            back: None,
            paints: false,
            switched: None,
            crop: Rect::default(),
            turn: before.turn,
            ratio: crop::FREE,
            scene,
            before,
            picker: Picker::default(),
            kept: None,
            view: None,
            place: Rect::default(),
            drawn_at: Instant::now(),
            layers: Default::default(),
            size_at: anim::Run::at(brushes.now().ratio),
            brushes,
            palette: false,
            shade: gpui::black(),
            ring: None,
            size_over: false,
            size_open: anim::Run::at(0.),
            zoom: 1.,
            pan: (0., 0.),
            fresh: Vec::new(),
            armed: None,
            typing: None,
            guides: [None; 2],
            hold: None,
            cursor: CursorStyle::Arrow,
            grid: anim::Run::at(0.),
            menu: None,
            menu_ghost: Default::default(),
            slots: Rc::default(),
            saving: false,
            coming: Rc::default(),
        }
    }

    /// Reads the photo and blurs the window behind, both in the background.
    fn load(&mut self, seen: Option<RgbaImage>, window: &mut Window, cx: &mut Context<Self>) {
        let blurred = cx.background_executor().spawn(async move { blurred(seen) });
        let source = self.source.clone();
        let read = cx.background_executor().spawn(async move {
            // The fonts of the words on the photo take a while the first time.
            draw::wide("a", scene::Face::Serif);
            let photo = attach::upright(backdrop::file_bytes(&source)?, |w, h| (w, h))?;
            anyhow::Ok((draw::dominant(&photo), photo))
        });
        cx.spawn_in(window, async move |this, cx| {
            let back = blurred.await;
            let _ = this.update(cx, |this, cx| {
                this.back = back;
                cx.notify();
            });
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok((fill, photo)) => {
                    this.fill = fill.map(|[r, g, b]| gpui::Rgba { r: r / 255., g: g / 255., b: b / 255., a: 1. }.into());
                    this.size = (photo.width() as f32, photo.height() as f32);
                    let (w, h) = this.size;
                    let side = if this.face.is_some() { (w.min(h), w.min(h)) } else { (w, h) };
                    let middle = Rect::new(((w - side.0) / 2.).floor(), ((h - side.1) / 2.).floor(), side.0, side.1);
                    this.crop = this.before.crop.unwrap_or(middle);
                    this.photo = Some(Arc::new(photo));
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("photo editor: {error:#}");
                    this.leave(Some(t("own_editor_failed")), window, cx);
                }
            });
        })
        .detach();
    }

    /// The photo in its own points
    fn whole(&self) -> Rect {
        Rect::new(0., 0., self.size.0, self.size.1)
    }

    /// The photo and what the crop adds to it
    fn canvas(&self) -> Rect {
        self.whole().united(self.crop)
    }

    fn edits(&self) -> Edits {
        let crop = Some(self.crop.rounded()).filter(|crop| *crop != self.whole());
        Edits { crop, turn: self.turn, enhance: self.enhance, items: self.scene.items.clone() }
    }

    fn leave(&mut self, tell: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        leave(self.owner.clone(), tell, window, cx);
    }

    /// Done: from the painting back to the crop, and from there into the box
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.waits() {
            return;
        }
        if self.paints {
            self.words_done(true, cx);
            return self.switch(false, cx);
        }
        let edits = self.edits();
        if let (Some(face), Some(photo)) = (&self.face, self.photo.clone()) {
            let whose = face.whose;
            return self.set_face(photo, edits, whose, window, cx);
        }
        let Some(photo) = self.photo.clone().filter(|_| edits != self.before) else {
            return self.leave(None, window, cx);
        };
        self.saving = true;
        cx.notify();
        let (source, scene) = (self.source.clone(), self.scene.clone());
        let work = cx.background_executor().spawn(async move { finished(&photo, source, edits, scene) });
        let (owner, which) = (self.owner.clone(), self.which);
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(ready) => {
                    let story = this.story;
                    let _ = owner.update(cx, |app, cx| {
                        if story {
                            app.story_edited(ready, cx);
                        } else if let Some(photo) = app.photos.iter_mut().find(|photo| photo.number == which) {
                            *photo = Attachment { number: which, ..ready };
                        }
                    });
                    this.leave(None, window, cx);
                }
                Err(error) => {
                    eprintln!("photo editor: {error:#}");
                    this.saving = false;
                    let _ = owner.update(cx, |app, cx| app.notify_user(t("own_editor_not_saved").into(), cx));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Done with the photo of a profile: it is what the button says.
    fn set_face(&mut self, photo: Arc<RgbImage>, edits: Edits, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        self.saving = true;
        cx.notify();
        let work = cx.background_executor().spawn(async move { cut(&photo, &edits) });
        let owner = self.owner.clone();
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(path) => {
                    this.leave(None, window, cx);
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |app, cx| app.face_ready(Photo::of(path), whose, window, cx));
                    });
                }
                Err(error) => {
                    eprintln!("photo editor: {error:#}");
                    this.saving = false;
                    let _ = owner.update(cx, |app, cx| app.notify_user(t("own_editor_not_saved").into(), cx));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What it means to set the photo, over it
    fn face_over(&self) -> Option<Div> {
        let face = self.face.as_ref().filter(|face| !self.paints && !face.about.is_empty())?;
        let words = div().max_w(px(460.)).text_center().text_color(c("mediaviewCaptionFg")).child(emoji::rich(&face.about));
        Some(div().absolute().top(px(22.)).left(px(22.)).right(px(22.)).flex().justify_center().child(words))
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.words_done(false, cx);
        match self.kept.take() {
            Some(kept) => {
                let version = self.scene.version + 1;
                self.scene = kept;
                self.scene.version = version;
                self.switch(false, cx);
            }
            None => self.leave(None, window, cx),
        }
    }

    fn switch(&mut self, paints: bool, cx: &mut Context<Self>) {
        self.kept = paints.then(|| self.scene.clone());
        (self.paints, self.switched, self.hold, self.menu) = (paints, Some(Instant::now()), None, None);
        (self.scene.chosen, self.armed) = (None, None);
        (self.zoom, self.palette) = (1., false);
        self.fresh.clear();
        self.coming = Rc::default();
        cx.notify();
    }

    /// For a picture that has been put and has not come yet
    fn waits(&self) -> bool {
        Rc::strong_count(&self.coming) > 1
    }

    /// Where the photo belongs now
    fn target(&self, held: bool) -> View {
        self.zoomed(View::fit(self.place, self.canvas(), self.turn, held && !self.paints))
    }

    /// adjustEnhance: a notch of the wheel over the photo is worth five.
    fn enhance_by(&mut self, notches: f32, at: Pt, cx: &mut Context<Self>) {
        let inside = self.view.is_some_and(|view| view.map_rect(self.canvas()).has(at));
        let amount = (self.enhance as f32 + (notches * 5.).round()).clamp(0., 100.) as u8;
        if self.story && inside && !self.saving && amount != self.enhance {
            (self.enhance, self.enhanced_at) = (amount, Some(Instant::now()));
            cx.notify();
        }
    }

    /// Improves the photo in the background. The one before stays until then.
    fn improve(&mut self, cx: &mut Context<Self>) {
        let amount = self.enhance;
        if self.enhancing || self.enhanced.as_ref().map_or(0, |(amount, _)| *amount) == amount {
            return;
        }
        if amount == 0 {
            self.enhanced = None;
            return;
        }
        let Some(photo) = self.photo.clone() else { return };
        self.enhancing = true;
        let work = cx.background_executor().spawn(async move { enhance::enhance(&photo, amount) });
        cx.spawn(async move |this, cx| {
            let ready = work.await;
            let _ = this.update(cx, |this, cx| {
                (this.enhancing, this.enhanced) = (false, Some((amount, Arc::new(ready))));
                cx.notify();
            });
        })
        .detach();
    }

    /// EnhanceIndicator: how much the photo is improved, while it changes
    fn enhance_over(&mut self, height: f32, now: Instant, window: &mut Window) -> Option<Div> {
        let shown = self.enhanced_at.is_some_and(|at| anim::since(at) < 600.);
        let (seen, moves) = self.enhance_seen.step(f32::from(shown), 350, now);
        if !shown && !moves {
            return None;
        }
        window.request_animation_frame();
        let line = |text: String, size: f32, middle: f32| {
            [("mediaviewControlBg", 2.), ("windowFgActive", 0.)].map(|(color, shift)| {
                let line = div().absolute().w_full().top(px(height * middle - size * 0.7 + shift)).text_center();
                let line = line.text_size(px(size)).line_height(px(size * 1.4)).font_weight(FontWeight::SEMIBOLD);
                line.text_color(c(color)).child(text.clone())
            })
        };
        let title = line(t("lng_photo_editor_enhance").into(), (height * 0.05).clamp(16., 36.), 0.22);
        let value = line(self.enhance.to_string(), (height * 0.09).clamp(30., 60.), 0.32);
        Some(div().absolute().size_full().opacity(anim::ease_out_quint(seen)).children(title).children(value))
    }

    /// Asks for the pictures of the layers as they are needed for a view.
    fn ask(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let sharp = view.scale * window.scale_factor();
        // Of a zoomed photo only what is seen, and a little around it
        let near = view.back_rect(self.place.grown(SKIP * 3.));
        let near = Rect::between((near.x.floor(), near.y.floor()), (near.right().ceil(), near.bottom().ceil()));
        let zooms = self.paints && self.zoom > 1.;
        if !zooms {
            self.layers[SHARP] = Layer { busy: self.layers[SHARP].busy, ..Layer::default() };
        }
        let asked = [
            Some((PHOTO, self.whole(), sharp / self.zoom)),
            zooms.then(|| (SHARP, self.whole().common(near), sharp)),
            Some((ITEMS, if zooms { self.canvas().common(near) } else { self.canvas() }, sharp)),
        ];
        for (at, region, sharp) in asked.into_iter().flatten() {
            let side = |length: f32| (length * sharp).round().max(1.) as u32;
            let version = if at == ITEMS { self.scene.version } else { 0 };
            let Some(photo) = self.photo.clone() else { return };
            let (enhance, photo) = self.enhanced.clone().unwrap_or((0, photo));
            let want = Want { region, size: (side(region.w), side(region.h)), version, enhance };
            let layer = &mut self.layers[at];
            if layer.busy || layer.has == Some(want) {
                continue;
            }
            layer.busy = true;
            let items = (at == ITEMS).then(|| self.scene.items.clone());
            let work = cx.background_executor().spawn(async move {
                match items {
                    Some(items) => draw::layer(&items, &photo, want.region, want.size)
                        .unwrap_or_else(|error| {
                            eprintln!("photo editor: {error:#}");
                            None
                        }),
                    None => Some(draw::part(&photo, want.region, want.size)),
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                let picture = work.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let new = Layer { has: Some(want), picture, ..Layer::default() };
                    if let Some((_, old)) = std::mem::replace(&mut this.layers[at], new).shown {
                        let _ = window.drop_image(old);
                    }
                    if at == ITEMS {
                        this.fresh.retain(|(version, _)| *version > want.version);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The pictures of the layers and where they lie in the window
    fn pictures(&mut self, view: View, window: &mut Window) -> Vec<(Bounds<Pixels>, Arc<RenderImage>)> {
        // On the points of the screen: a picture between them has dark edges.
        let sharp = window.scale_factor();
        let whole = |length: f32| (length * sharp).round() / sharp;
        let mut pictures = Vec::new();
        for layer in &mut self.layers {
            let (Some(has), Some(picture)) = (layer.has, &layer.picture) else { continue };
            if layer.shown.as_ref().is_none_or(|(turn, _)| *turn != view.turn) {
                let new = (view.turn, opaque_bgra(draw::turned(picture.clone(), view.turn)));
                if let Some((_, old)) = layer.shown.replace(new) {
                    let _ = window.drop_image(old);
                }
            }
            if let Some((_, image)) = &layer.shown {
                let Rect { x, y, w, h } = view.map_rect(has.region);
                pictures.push((bounds(Rect::new(whole(x), whole(y), whole(w), whole(h))), image.clone()));
            }
        }
        pictures
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let place = keys::place(&event.keystroke, cx);
        if self.typing.as_ref().is_some_and(|typing| typing.is_focused(window, cx)) {
            // The other keys are letters for the field.
            if place.as_deref() == Some("escape") {
                cx.stop_propagation();
                self.words_done(false, cx);
                window.focus(&self.focus, cx);
            }
            return;
        }
        if self.picker_typed(window, cx) {
            if place.as_deref() == Some("escape") {
                cx.stop_propagation();
                self.picker_escape(window, cx);
            }
            return;
        }
        // Nothing below the editor hears a key.
        cx.stop_propagation();
        // Nothing is done under a hand that is drawing: preventHandleKeyPress.
        if self.hold.is_some() || self.saving {
            return;
        }
        // The sign itself: every layout has it on another key.
        if event.keystroke.key_char.as_deref() == Some("?") {
            if !event.is_held {
                self.open_menu(Menu::Legend, window, cx);
            }
            return;
        }
        let chosen = self.paints && self.scene.thing().is_some();
        match place.as_deref() {
            Some("escape") if self.menu.is_some() => self.menu = None,
            Some("escape") if self.palette => self.palette = false,
            Some("escape") if self.armed.is_some() => self.armed = None,
            Some("escape") if chosen => self.scene.chosen = None,
            Some("ctrl-z") if self.paints => self.step(true, cx),
            Some("ctrl-shift-z" | "ctrl-y") if self.paints => self.step(false, cx),
            Some("ctrl-v") if self.paints => self.paste(cx),
            Some("delete" | "backspace") if chosen => self.scene.delete(),
            Some("ctrl-d") if chosen => self.scene.double(),
            Some("ctrl-s") if chosen => self.scene.flip(),
            Some("ctrl-]") if chosen => self.scene.shift(true),
            Some("ctrl-[") if chosen => self.scene.shift(false),
            Some("escape") => self.cancel(window, cx),
            Some("tab") => _ = step_focus(true, &self.focus.clone(), window, cx),
            Some("shift-tab") => _ = step_focus(false, &self.focus.clone(), window, cx),
            // A button with the focus is pressed by GPUI itself.
            Some("enter") if self.focus.is_focused(window) && !event.is_held => self.done(window, cx),
            _ => return,
        }
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.photo.is_none() || self.saving || self.hold.is_some() {
            return;
        }
        let (place, held) = (at(event.position), event.modifiers.control);
        match event.button {
            MouseButton::Left if !self.paints => self.crop_press(place, held),
            // The size is changed under the words that are typed.
            MouseButton::Left if self.size_press(place) => return cx.notify(),
            MouseButton::Left => self.press(place, event.click_count, window, cx),
            MouseButton::Middle if self.zoom > 1. => self.hold = Some(Hold::Pan(place)),
            MouseButton::Right if self.armed.is_some() => self.armed = None,
            MouseButton::Right if self.paints && self.typing.is_none() => self.thing_menu(event.position, cx),
            _ => return,
        }
        if self.typing.is_none() {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// A press on the photo while it is painted
    fn press(&mut self, at: Pt, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = false;
        let Some(view) = self.view else { return };
        let typed = self.typing.is_some();
        if self.words_press(at, clicks, window, cx) {
            return;
        }
        if self.thing_press(at, view) {
            if clicks == 2 && self.armed.is_none() {
                self.hold = None;
                self.words_edit(window, cx);
            }
            return;
        }
        self.scene.chosen = None;
        // The press that ends the typing does not draw.
        if !typed && view.map_rect(self.canvas()).has(at) {
            self.hold = Some(Hold::Stroke { from: at, path: vec![view.back(at)], drags: false });
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = at(event.position);
        match &self.hold {
            Some(Hold::Crop(drag)) => {
                let seen = drag.to(at);
                self.crop_to(seen);
            }
            Some(Hold::Stroke { .. }) => self.stroke_to(at),
            Some(Hold::Thing { .. }) => self.thing_move(at, event.modifiers),
            Some(Hold::Words(from)) => {
                let from = *from;
                self.words_drag(from, at, window, cx);
            }
            Some(Hold::Size) => self.size_to(at),
            Some(Hold::Shade { area, light }) => {
                let (area, light) = (*area, *light);
                self.shade_to(at, area, light);
            }
            Some(Hold::Pan(from)) => {
                let from = *from;
                self.pan_to(from, at);
                self.hold = Some(Hold::Pan(at));
            }
            None => {
                let before = (self.cursor, self.size_over);
                self.cursor = if self.paints { self.thing_cursor(at) } else { self.crop_cursor(at) };
                self.size_over = self.paints && self.over_size(at);
                if before == (self.cursor, self.size_over) {
                    return;
                }
            }
        }
        cx.notify();
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        match self.hold.take() {
            None => return,
            Some(Hold::Stroke { path, .. }) => self.stroke_end(&path),
            Some(Hold::Thing { grip, drags, .. }) => self.thing_drop(grip, drags),
            // One step back for the whole drag
            Some(Hold::Size | Hold::Shade { .. }) if self.typing.is_none() => self.scene.settle(),
            Some(_) => {}
        }
        cx.notify();
    }

    /// The area under the bars: the photo with everything over it
    fn stage(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pictures = self.pictures(view, window);
        let ready = self.photo.is_some();
        let crop = view.map_rect(self.crop);
        // A drag leaves a little noise in the numbers.
        let grown = !self.whole().grown(0.5).holds(self.crop);
        let (fill, place) = (self.fill, self.place);
        let over = (!self.paints && ready).then(|| self.crop_over(view, window));
        let size = (self.paints && ready).then(|| self.size_over_canvas(Instant::now(), window));
        let mut strokes: Vec<_> = self.fresh.iter().map(|(_, line)| (line.clone(), true)).collect();
        if let Some(Hold::Stroke { path, .. }) = &self.hold {
            strokes.push((self.stroke(path), false));
        }
        let things = self.paints.then(|| self.thing_over(view));
        let words = self.paints.then(|| self.words_over(view, window, cx));
        let field = self.words_field(view);
        let edge = view.map_rect(self.canvas());
        let this = cx.weak_entity();
        let drawing = canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                // The painted area ends where the photo may be, not at the bars.
                let mask = gpui::ContentMask { bounds: bounds(place.grown(frame::POINT)).intersect(&area) };
                window.with_content_mask(Some(mask), |window| {
                    if grown && ready {
                        let [top, bottom] = fill;
                        let shade = linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.));
                        window.paint_quad(gpui::fill(bounds(crop), shade));
                    }
                    for (bounds, image) in pictures {
                        let _ = window.paint_image(bounds, bounds, Default::default(), image, 0, false);
                    }
                    let edge = gpui::ContentMask { bounds: bounds(edge) };
                    window.with_content_mask(Some(edge), |window| {
                        for (line, finished) in &strokes {
                            paint::paint_stroke(line, *finished, view, window);
                        }
                    });
                    if let Some(things) = things {
                        things(window);
                    }
                    if let Some(words) = words {
                        words(window);
                    }
                });
                if let Some(over) = over {
                    over(window);
                }
                if let Some(size) = size {
                    size(window);
                }
                let view = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        let _ = view.update(cx, |this, cx| this.mouse_move(event, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = this.update(cx, |this, cx| this.mouse_up(cx));
                    }
                });
            },
        );
        div()
            .id("editor-stage")
            .absolute()
            .size_full()
            .cursor(self.cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(Self::wheel))
            .child(drawing.absolute().size_full())
            .children(field)
    }

    /// An IconButton of a bar. `on` gives it the colour of what is chosen.
    fn icon_button(&self, id: &'static str, name: &'static str, on: bool, scale: f32) -> Stateful<Div> {
        self.icon_button_as(id, name, on.then_some("lightButtonFg"), scale)
    }

    /// The same with a colour of its own, which the mouse does not change
    fn icon_button_as(&self, id: &'static str, name: &'static str, color: Option<&'static str>, scale: f32) -> Stateful<Div> {
        let middle = || div().absolute().inset_0().flex().items_center().justify_center();
        let usual = middle().child(icon(name, c(color.unwrap_or("mediaviewPipControlsFg")), scale));
        self.plain_button(id).map(|el| match color.is_some() {
            true => el.child(usual),
            false => el.child(usual.group_hover(id, |s| s.invisible())).child(
                middle()
                    .invisible()
                    .group_hover(id, |s| s.visible())
                    .child(icon(name, c("mediaviewPipControlsFgOver"), scale)),
            ),
        })
    }

    fn plain_button(&self, id: &'static str) -> Stateful<Div> {
        let button = self
            .remembered(id)
            .group(id)
            .flex_none()
            .size(px(BAR))
            .rounded_full()
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "shadowFg"));
        key_stop(button, "shadowFg")
    }

    /// A button whose place is known: a menu may open over it.
    fn remembered(&self, id: &'static str) -> Stateful<Div> {
        let slots = self.slots.clone();
        let place = canvas(move |bounds, _, _| slots.borrow_mut().insert(id, bounds), |_, _, _, _| {});
        div().id(id).relative().child(place.absolute().size_full())
    }

    fn done_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        edge_button("editor-done", self.done_words(), "mediaviewTextLinkFg")
            // photoEditorButtonDisabledOpacity
            .when(self.saving || self.waits(), |el| el.opacity(0.35))
            .on_click(cx.listener(|this, _, window, cx| this.done(window, cx)))
    }

    fn done_words(&self) -> &'static str {
        match self.face.as_ref().filter(|_| !self.paints) {
            Some(face) if !face.whose.making => Rustgram::face_button(face.whose),
            _ => t("lng_box_done"),
        }
    }

    fn cancel_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        edge_button("editor-cancel", t("lng_cancel"), "mediaviewCaptionFg")
            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))
    }

    /// A press on a button that has a menu: it opens over the button, with
    /// its lower right corner at the upper right one of the button, or closes.
    fn open_menu(&mut self, menu: Menu, window: &Window, cx: &mut Context<Self>) {
        let button = menu.button();
        let slot = self.slots.borrow().get(button).copied().unwrap_or_default();
        let at = match menu {
            // In the middle of the window, with the margin of emojiPanMargins
            Menu::Stickers => point((window.viewport_size().width + px(stickers::WIDTH)) / 2., slot.top() - px(10.)),
            // photoEditorKeysMenuSkip
            Menu::Legend => point(slot.left(), slot.top() - px(6.)),
            _ => slot.top_right(),
        };
        let open = self.menu.is_some_and(|(menu, _)| menu.button() == button);
        self.menu = if open { None } else { Some((menu, at)) };
        cx.notify();
    }

    /// KeysLegendButton at the left of the lower bar, if there is room for it
    fn keys_button(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let bar = (window.viewport_size().width.as_f32() - BAR_WIDTH) / 2.;
        let button = self.icon_button(Menu::Legend.button(), "photo_editor_keyboard", false, scale);
        let button = tip(button, t("lng_photo_editor_keys_tooltip"));
        let button = button.on_click(cx.listener(|this, _, window, cx| this.open_menu(Menu::Legend, window, cx)));
        // photoEditorKeysButtonLeft
        (bar >= 16. + BAR).then(|| div().absolute().left(px(16.)).bottom(px(SKIP)).child(button))
    }

    fn render_menu(&mut self, scale: f32, now: Instant, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The field of the panel goes with it, and the keys come back.
        if !matches!(self.menu, Some((Menu::Stickers, _))) && self.picker_typed(window, cx) {
            window.focus(&self.focus, cx);
        }
        let gone = self.menu_ghost.step(self.menu.as_ref(), now);
        let seen = gone.as_ref().map(|(_, seen)| *seen);
        if seen.is_some() {
            window.request_animation_frame();
        }
        let (menu, at) = self.menu.or(gone.map(|(menu, _)| menu))?;
        Some(anim::with_seen(seen, || {
            let rows = match menu {
                Menu::Ratio => self.ratio_rows(scale, cx),
                Menu::Color => self.color_rows(cx),
                Menu::Shapes => self.shape_rows(scale, cx),
                Menu::Stickers => self.picker_rows(scale, at.y.as_f32() - title_height() - 10., cx),
                Menu::Legend => self.legend_rows(window),
                Menu::Thing => self.thing_rows(scale, cx),
                Menu::Font => self.font_rows(scale, cx),
            };
            // The menu of a thing opens at the mouse, the others over their buttons.
            let anchor = match menu {
                Menu::Thing | Menu::Font => Anchor::TopLeft,
                Menu::Legend => Anchor::BottomLeft,
                _ => Anchor::BottomRight,
            };
            panel(at, anchor, rows, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                // Its own button closes it with the click.
                if this.slots.borrow().get(menu.button()).is_none_or(|slot| !slot.contains(&event.position)) {
                    this.menu = None;
                    cx.notify();
                }
            }))
        }))
    }
}

/// EdgeButton: Cancel and Done at the ends of a bar
fn edge_button(id: &'static str, label: &'static str, color: &'static str) -> Stateful<Div> {
    let back = div()
        .absolute()
        .inset(px(4.)) // photoEditorEdgeButtonMargins
        .rounded_full()
        .overflow_hidden()
        .group_hover(id, |s| s.bg(c("shadowFg")))
        .child(anim::ripple_of("ripple", anim::Shape::Rounded(20.), "shadowFg"));
    let button = div()
        .id(id)
        .group(id)
        .relative()
        .h_full()
        .px(px(22.)) // photoEditorTextButtonPadding
        .rounded_full()
        .flex()
        .items_center()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(color))
        .cursor_pointer()
        .child(back)
        .child(label);
    key_stop(button, "shadowFg")
}

/// ButtonBar: the buttons with the same room between them, and what is at
/// one end takes as much as what is at the other
fn bar(first: Stateful<Div>, middle: Vec<AnyElement>, (done, last): (&str, Stateful<Div>), window: &Window) -> Div {
    // Both words in the font of these buttons, with their paddings
    let wide = |text| crate::ui::measure(text, 1000., FontWeight::SEMIBOLD, window).0 / 13. * 14. + 44.;
    let end = wide(t("lng_cancel")).max(wide(done)).ceil();
    let cell = || div().h_full().w(px(end)).flex();
    pill(SKIP, window)
        .justify_between()
        .child(cell().child(first))
        .children(middle)
        .child(cell().justify_end().child(last))
}

/// The plate of a bar, so far from the lower edge
fn pill(bottom: f32, window: &Window) -> Div {
    // Not wider than the window
    let width = BAR_WIDTH.min(window.viewport_size().width.as_f32());
    div()
        .absolute()
        .bottom(px(bottom))
        .left_1_2()
        .ml(px(-width / 2.))
        .w(px(width))
        .h(px(BAR))
        .px(px(2.)) // photoEditorButtonBarPadding
        .rounded_full()
        .bg(c("radialBg")) // roundedBg
        .occlude()
        .flex()
}

/// An entry of mediaviewMenu
fn row(id: &'static str, label: impl Into<gpui::SharedString>, picture: Option<gpui::Img>) -> Stateful<Div> {
    let entry = div()
        .id(id)
        .relative()
        .pl(px(54.)) // itemPadding
        .pr(px(17.))
        .py(px(8.))
        .flex()
        .justify_between()
        .cursor_pointer()
        .hover(|s| s.bg(c("groupCallMenuBgOver")))
        .child(anim::ripple_of("ripple", anim::Shape::Rect, "groupCallMenuBgRipple"))
        .children(picture.map(|picture| picture.absolute().left(px(15.)).top(px(5.))))
        .child(label.into());
    key_stop(entry, "groupCallMenuBgOver")
}

/// photoEditorCropRatioMenu, with one of its corners at a point
fn panel(
    at: Point<Pixels>,
    anchor: Anchor,
    rows: Vec<Stateful<Div>>,
    close: impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let body = div()
        .relative()
        .occlude()
        .min_w(px(108.)) // widthMin
        // A single row is a panel with its own edges.
        .when(rows.len() > 1, |el| el.py(px(8.)))
        .text_color(c("groupCallMembersFg"))
        .whitespace_nowrap()
        .on_mouse_down_out(close)
        .children(rows)
        .children(anim::shield());
    let id = gpui::SharedString::from(format!("editor-menu-{}-{}", at.x.as_f32(), at.y.as_f32()));
    let grown = anim::unfold(id, body, at, c("groupCallMenuBg"));
    deferred(anchored().anchor(anchor).position(at).snap_to_window_with_margin(px(8.)).child(grown)).with_priority(1).into_any_element()
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (scale, now) = (window.scale_factor(), Instant::now());
        let whole = window.viewport_size();
        let (width, height) = (whole.width.as_f32(), whole.height.as_f32());
        // photoEditorContentMargins
        let told = if self.face.as_ref().is_some_and(|face| !face.about.is_empty()) { ABOUT } else { 0. };
        let top = title_height() + SKIP + told;
        self.place = Rect::new(SKIP, top, (width - SKIP * 2.).max(1.), (height - top - CONTROLS).max(1.));
        let target = self.target(window.modifiers().control);
        let ms = anim::since(std::mem::replace(&mut self.drawn_at, now));
        let view = match self.view {
            // The photo stays under the mouse while its crop changes.
            Some(view) if matches!(self.hold, Some(Hold::Crop(_))) => view,
            Some(view) if self.photo.is_some() => {
                let (view, there) = view.follow(target, ms, self.size);
                if !there {
                    window.request_animation_frame();
                }
                view
            }
            _ => target,
        };
        self.view = self.photo.is_some().then_some(view);
        self.improve(cx);
        self.ask(target, window, cx);
        let stage = self.stage(view, window, cx);
        // A click on a button of the bars leaves the words where they are.
        if let Some(typing) = self.typing.as_ref().filter(|typing| !typing.is_focused(window, cx)) {
            typing.focus(window, cx);
        }
        // The bar that is there goes down, and then the other one comes up.
        let since = self.switched.map_or(f32::MAX, anim::since) / SWITCH as f32;
        if since < 2. {
            window.request_animation_frame();
        }
        let away = CONTROLS * if since < 1. { anim::ease_in_circ(since) } else { 1. - anim::ease_out_circ((since - 1.).min(1.)) };
        let bars = match self.paints == (since >= 1.) {
            true => self.paint_bars(scale, window, cx),
            false => self.crop_bar(scale, window, cx),
        };
        let keys = self.keys_button(scale, window, cx);
        let told = self.enhance_over(height, now, window);
        let menu = self.render_menu(scale, now, window, cx);
        div()
            .id("photo-editor")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .occlude()
            .on_key_down(cx.listener(Self::key))
            // Ctrl gives room around the photo.
            .on_modifiers_changed(|_, window, _| window.refresh())
            .child(behind(self.back.clone(), whole))
            .child(stage)
            .children(told)
            .children(self.face_over())
            .child(div().absolute().size_full().top(px(away)).child(bars).children(keys))
            .children(menu)
            // What is changed now would not be in the picture that is being made.
            .when(self.saving, |el| el.child(div().absolute().size_full().occlude()))
    }
}
