//! What a page behind a link is about, below or above the text of the message.

use crate::kit::lang::t;
use crate::{
    kit::emoji,
    kit::icons::icon,
    telegram::model::{Media, Message},
    messages::rich::Link,
    telegram::td::{blurred, photo_media, still_file},
    kit::theme::c,
    ui::RowContext,
};
use gpui::{Div, FontWeight, Hsla, ObjectFit, Stateful, div, img, prelude::*, px};
use tdlib_rs::{
    enums::{LinkPreviewAlbumMedia, LinkPreviewType as Kind, MessageContent},
    types,
};

/// Wide enough for a large picture
const WIDTH: f32 = 360.;
const SMALL: f32 = 48.;

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub url: String,
    pub site: String,
    pub title: String,
    pub text: String,
    pub picture: Option<Media>,
    pub large: bool,
    /// Whether there is a film behind the picture
    pub film: bool,
    /// Whether it stands above the text
    pub above: bool,
    /// Whether it can be read right here
    pub instant: bool,
    /// The other photos of an album, which are looked at with the first one
    pub more: Vec<Media>,
}

impl Page {
    /// Whether a click on the picture shows it: otherwise it opens the page,
    /// as the words about it do (WebPage::replaceAttachLink).
    pub fn shows_picture(&self) -> bool {
        let silent = self.site.is_empty() && self.title.is_empty() && self.text.is_empty();
        self.picture.is_some() && !self.film && (silent || !self.more.is_empty())
    }
}

pub type Picture<'a> = Option<(Media, &'a types::File)>;

pub fn of_photo(photo: &types::Photo) -> Picture<'_> {
    photo_media(&photo.sizes, &photo.minithumbnail)
}

fn of_face(photo: &types::ChatPhoto) -> Picture<'_> {
    photo_media(&photo.sizes, &photo.minithumbnail)
}

pub fn of_video<'a>(video: &'a types::Video, cover: &'a Option<types::Photo>) -> Picture<'a> {
    if let Some(cover) = cover {
        return of_photo(cover);
    }
    let file = video.thumbnail.as_ref().and_then(still_file)?;
    let media = Media {
        file: file.id,
        full: file.id,
        thumb: file.id,
        width: video.width.max(1) as f32,
        height: video.height.max(1) as f32,
        preview: blurred(&video.minithumbnail),
        veiled: false,
        ..crate::telegram::model::demo_media(crate::telegram::model::MediaKind::Photo)
    };
    Some((media, file))
}

/// The page of a message, and its picture to download.
pub fn page(content: &MessageContent) -> Option<(Page, Option<&types::File>)> {
    let MessageContent::MessageText(m) = content else { return None };
    let link = m.link_preview.as_ref()?;
    let (picture, film) = match &link.r#type {
        Kind::Photo(m) => (of_photo(&m.photo), false),
        Kind::App(m) => (of_photo(&m.photo), false),
        Kind::Article(m) => (m.photo.as_ref().and_then(of_photo), false),
        Kind::WebApp(m) => (m.photo.as_ref().and_then(of_photo), false),
        Kind::EmbeddedVideoPlayer(m) => (m.thumbnail.as_ref().and_then(of_photo), true),
        Kind::EmbeddedAnimationPlayer(m) => (m.thumbnail.as_ref().and_then(of_photo), true),
        Kind::Video(m) => (of_video(&m.video, &m.cover), true),
        Kind::Chat(m) => (m.photo.as_ref().and_then(of_face), false),
        Kind::User(m) => (m.photo.as_ref().and_then(of_face), false),
        Kind::Album(m) => match m.media.first() {
            Some(LinkPreviewAlbumMedia::Photo(first)) => (of_photo(&first.photo), false),
            Some(LinkPreviewAlbumMedia::Video(first)) => (of_video(&first.video, &None), true),
            None => (None, false),
        },
        _ => (None, false),
    };
    let (picture, file) = picture.unzip();
    // ponytail: the films of an album are left out, they open with the page.
    let photo = |media: &LinkPreviewAlbumMedia| match media {
        LinkPreviewAlbumMedia::Photo(m) => of_photo(&m.photo).map(|(media, _)| media),
        LinkPreviewAlbumMedia::Video(_) => None,
    };
    let more = match &link.r#type {
        Kind::Album(m) => m.media.iter().skip(1).filter_map(photo).collect(),
        _ => Vec::new(),
    };
    let page = Page {
        more,
        url: link.url.clone(),
        site: link.site_name.clone(),
        title: match link.title.as_str() {
            "" => link.author.clone(),
            title => title.into(),
        },
        text: link.description.text.clone(),
        large: picture.is_some() && link.show_large_media,
        picture,
        film,
        above: link.show_above_text,
        instant: link.instant_view_version > 0,
    };
    // Nothing worth a frame
    if page.site.is_empty() && page.title.is_empty() && page.text.is_empty() && page.picture.is_none() {
        return None;
    }
    Some((page, file))
}

pub fn width(max: f32) -> f32 {
    WIDTH.min(max)
}

pub fn view(
    message: &Message,
    page: &Page,
    accent: Hsla,
    width: f32,
    context: &RowContext,
) -> Stateful<Div> {
    let path = page.picture.as_ref().and_then(|media| context.files.get(&media.file)).cloned();
    let blurry = page.picture.as_ref().and_then(|media| media.preview.clone());
    // The picture, or what little is known of it
    let shown = |w: f32, h: f32| {
        div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(accent.opacity(0.1))
            .map(|el| {
                let whole = |image: gpui::Img| {
                    image.size_full().rounded(px(4.)).object_fit(ObjectFit::Cover)
                };
                match (path.clone(), blurry.clone()) {
                    (Some(path), _) => el.child(whole(img(path))),
                    (None, Some(blurry)) => el.child(whole(img(blurry))),
                    _ => el,
                }
            })
    };
    let shows = page.shows_picture() && context.chosen.is_none();
    // The click on the picture, over that on the page
    let opened = |el: Div| {
        let (view, chat, id) = (context.view.clone(), context.chat, message.id);
        el.id(("page-picture", id as u64)).when(shows, |el| {
            el.cursor_pointer().on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| this.view_page_pictures(chat, id, window, cx));
            })
        })
    };
    let inner = width - 18.;
    let large = page.picture.as_ref().filter(|_| page.large).map(|media| {
        let height = (inner * media.height / media.width.max(1.)).clamp(60., 260.);
        opened(shown(inner, height).mt(px(5.)).when(page.film, |el| {
            el.child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .size(px(44.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c("msgDateImgBg"))
                        .child(icon("history_file_play", c("msgDateImgFg"), context.scale)),
                ),
            )
        }))
    });
    let small = (page.picture.is_some() && !page.large).then(|| opened(shown(SMALL, SMALL)));
    let words = div()
        .flex_1()
        .min_w_0()
        .when(!page.site.is_empty(), |el| {
            el.child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .child(emoji::text(&page.site)),
            )
        })
        .when(!page.title.is_empty(), |el| {
            el.child(
                div()
                    .line_clamp(2)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&page.title)),
            )
        })
        .when(!page.text.is_empty(), |el| {
            // The page itself has the rest.
            let lines = if page.large { 4 } else { 6 };
            let words = div().child(emoji::text(page.text.trim()));
            // What a message was before it was changed is there as a whole.
            el.child(if page.url.is_empty() { words } else { words.line_clamp(lines) })
        });
    let (view, url) = (context.view.clone(), page.url.clone());
    div()
        .id(("page", message.id as u64))
        .relative()
        .w(px(width))
        .pl(px(10.))
        .pr(px(8.))
        .py(px(5.))
        .rounded(px(5.))
        .overflow_hidden()
        .bg(accent.opacity(0.1))
        .child(div().absolute().left_0().top_0().h_full().w(px(3.)).bg(accent))
        .child(div().flex().gap(px(8.)).child(words).children(small))
        .children(large)
        .when(page.instant && context.chosen.is_none(), |el| {
            let (view, url) = (context.view.clone(), page.url.clone());
            el.child(
                div()
                    .id(("page-instant", message.id as u64))
                    .mt(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(accent.opacity(0.3))
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .child(t("own_instant_view"))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = view
                            .update(cx, |this, cx| this.open_article(url.clone(), window, cx));
                    }),
            )
        })
        .when(context.chosen.is_none() && !url.is_empty(), |el| {
            el.cursor_pointer().on_click(move |_, window, cx| {
                let link = Link::Hidden(url.clone());
                let _ = view.update(cx, |this, cx| this.follow(link, window, cx));
            })
        })
}
