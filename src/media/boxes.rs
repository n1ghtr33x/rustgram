//! Boxes that the settings about media open: what comes by itself in one
//! kind of chats, and where the downloads go.

use crate::{
    kit::anim::{self, Ghost},
    kit::boxes::{button, buttons, heading, label},
    kit::lang::{t, tf, tn},
    kit::theme::c,
    media::{
        options::{self, Kind, Limits},
        power::Choice,
        save::Place,
        viewer_film::{Look, slider},
    },
    settings::{account::Purpose, window::Exceptions},
    settings::window::{choice, gap, head, plain_row, toggle},
    ui::Rustgram,
};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, KeyDownEvent, MouseButton, Point, SharedString, Window,
    anchored, deferred, div, prelude::*, px,
};
use std::{cell::RefCell, time::Instant};

/// What a box is about, with what has been chosen in it but not saved yet
#[derive(Clone)]
pub enum About {
    /// A kind of chats, and its limits
    Auto(usize, Limits),
    Folder(Place),
    /// Files of the list of downloads that are to be deleted from the disk,
    /// and whether these are all of them
    Erase(Vec<i32>, bool),
    /// What TDLib keeps (`cache.rs`)
    Cache,
    /// What stands still (`power.rs`)
    Power(Choice),
}

#[derive(Default)]
struct Boxes {
    open: Option<(About, FocusHandle)>,
    gone: Ghost<(About, FocusHandle)>,
}

thread_local! {
    static BOXES: RefCell<Boxes> = RefCell::default();
}

/// Fills the window over everything, wherever it stands in the page. `leaves`
/// tells that it fades away, which takes more than one picture.
#[derive(IntoElement)]
struct Over {
    child: AnyElement,
    leaves: bool,
}

impl RenderOnce for Over {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        if self.leaves {
            window.request_animation_frame();
        }
        let size = window.viewport_size();
        let whole = div().w(size.width).h(size.height).child(self.child);
        deferred(anchored().position(Point::default()).child(whole)).with_priority(2)
    }
}

/// A part of the box (AutoDownloadBox::setupContent)
struct Part {
    title: &'static str,
    kinds: &'static [(Kind, &'static str)],
    /// The kinds that share the limit, and what it is when all of them are off
    sized: &'static [Kind],
    usual: u32,
}

/// What comes by itself, and what plays
const PARTS: [Part; 2] = [
    Part {
        title: "lng_media_auto_title",
        kinds: &[(Kind::Photo, "lng_media_photo_title"), (Kind::File, "lng_media_file_title")],
        sized: &[Kind::File],
        usual: 10,
    },
    Part {
        title: "lng_media_auto_play",
        kinds: &[
            (Kind::Round, "lng_media_video_messages_title"),
            (Kind::Film, "lng_media_video_title"),
            (Kind::Gif, "lng_media_animation_title"),
        ],
        sized: &[Kind::Round, Kind::Film, Kind::Gif],
        usual: 50,
    },
];

/// kSizeValueCount and the steps of the limit (SizeLimitByIndex), in megabytes
const STEPS: u32 = 100;
fn step(index: u32) -> u32 {
    match index + 1 {
        i @ ..=10 => i,
        i @ ..=30 => 10 + (i - 10) * 2,
        i @ ..=40 => 50 + (i - 30) * 5,
        i @ ..=60 => 100 + (i - 40) * 10,
        i @ ..=70 => 300 + (i - 60) * 20,
        i @ ..=80 => 500 + (i - 70) * 50,
        i @ ..=90 => 1000 + (i - 80) * 100,
        i => 2000 + (i - 90) * 200,
    }
}

/// A slider of the settings: defaultContinuousSlider with seekSize 15.
pub fn line(id: &'static str, value: f32, change: impl Fn(f32, bool, &mut Window, &mut App) + 'static) -> Div {
    let active = c("mediaPlayerActiveFg");
    let look = Look {
        active,
        over: active,
        rest: c("mediaPlayerInactiveFg"),
        got: (0., active),
        line: 3.,
        mark: 15.,
        always: true,
        seen: 1.,
    };
    // autoDownloadLimitPadding
    div().px(px(22.)).py(px(8.)).child(div().h(px(15.)).child(slider(id, value, look, Vec::new(), change)))
}

/// A name and what is chosen on its right
pub fn named(name: &'static str, value: String) -> Div {
    div()
        .px(px(22.))
        .pt(px(10.))
        .flex()
        .justify_between()
        .gap(px(8.))
        .text_size(px(14.))
        .child(name)
        .child(div().text_color(c("windowActiveTextFg")).child(value))
}

/// Forgets the box: another page of the settings has come.
pub fn forget() {
    BOXES.set(Boxes::default());
}

impl Rustgram {
    pub fn open_media_box(&mut self, about: About, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        BOXES.with_borrow_mut(|boxes| boxes.open = Some((about, focus)));
        cx.notify();
    }

    pub(super) fn close_media_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        BOXES.with_borrow_mut(|boxes| boxes.open = None);
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    /// The box is of the account in front, and it does not wait for its return.
    pub fn forget_media_box(&mut self) {
        BOXES.take();
    }

    /// Changes what is chosen in the open box.
    pub(super) fn media_box_choose(&mut self, change: impl FnOnce(&mut About), cx: &mut Context<Self>) {
        BOXES.with_borrow_mut(|boxes| {
            if let Some((about, _)) = &mut boxes.open {
                change(about);
            }
        });
        cx.notify();
    }

    fn take_media_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let about = BOXES.with_borrow(|boxes| boxes.open.as_ref().map(|(about, _)| about.clone()));
        self.close_media_box(window, cx);
        match about {
            Some(About::Auto(source, limits)) => self.set_limits(source, limits, cx),
            Some(About::Folder(place)) => self.set_place(place, cx),
            Some(About::Erase(files, all)) => self.erase_downloads(files, all, cx),
            Some(About::Power(choice)) => self.set_power(choice, cx),
            Some(About::Cache) | None => {}
        }
    }

    /// The box that is open over the settings, or the one that fades away.
    pub fn media_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The box of its exceptions stands in its place, and then it is back.
        if matches!(self.dialog, Some(crate::kit::boxes::Dialog::Except(_))) {
            return None;
        }
        let (shown, seen) = BOXES.with_borrow_mut(|boxes| {
            let Boxes { open, gone } = boxes;
            match gone.step_for(open.as_ref(), Instant::now(), anim::BOX_DURATION) {
                Some((last, seen)) => (Some(last), Some(seen)),
                None => (open.clone(), None),
            }
        });
        let (about, focus) = shown?;
        let child = anim::with_seen(seen, || self.media_box_frame(&about, &focus, cx));
        Some(Over { child, leaves: seen.is_some() }.into_any_element())
    }

    fn media_box_frame(&self, about: &About, focus: &FocusHandle, cx: &mut Context<Self>) -> AnyElement {
        let padded = |body: Div| div().px(px(24.)).pb(px(8.)).child(body);
        let (title, body, action, color) = match about {
            About::Auto(source, limits) => {
                let body = self.auto_box(*limits, cx).child(self.auto_exceptions(*source, cx));
                (t("lng_profile_settings_section"), body, "lng_connection_save", "lightButtonFg")
            }
            About::Folder(place) => {
                (t("lng_download_path_header"), self.downloads_place_box(place, cx), "lng_connection_save", "lightButtonFg")
            }
            About::Erase(files, all) => {
                let (sure, cloud) = match (all, files.len()) {
                    (false, 1) => (t("lng_downloads_delete_sure_one"), t("lng_downloads_delete_in_cloud_one")),
                    _ => (t("lng_downloads_delete_sure_all"), t("lng_downloads_delete_in_cloud")),
                };
                let words = div().child(label(sure)).child(label(cloud).pt(px(22.)));
                // A plain question has no title: MakeConfirmBox.
                ("", padded(words).pt(px(22.)), "lng_box_delete", "attentionButtonFg")
            }
            About::Cache => (t("lng_local_storage_title"), self.cache_box(cx), "lng_close", "lightButtonFg"),
            About::Power(choice) => {
                (t("lng_settings_power_title"), self.power_box(*choice, cx), "lng_settings_save", "lightButtonFg")
            }
        };
        let frame = div()
            // boxWidth and boxWideWidth
            .w(px(if matches!(about, About::Cache | About::Power(_)) { 364. } else { 320. }))
            .max_h_full()
            .rounded(px(8.)) // boxRadius
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::layer())
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children((!title.is_empty()).then(|| heading(title)))
            .child(crate::kit::scroll::scrolled(
                "media-box-scroll",
                div().id("media-box-body").flex_1().min_h_0().overflow_y_scroll().child(body),
                |bar| bar.solid().edges(),
            ))
            .child(
                buttons()
                    .children((!matches!(about, About::Cache)).then(|| {
                        button("media-box-cancel", t("lng_cancel"), "lightButtonFg")
                            .on_click(cx.listener(|this, _, window, cx| this.close_media_box(window, cx)))
                    }))
                    .child(
                        button("media-box-ok", t(action), color)
                            .on_click(cx.listener(|this, _, window, cx| this.take_media_box(window, cx))),
                    ),
            );
        let frame = anim::show_as("media-box-in", anim::BOX_DURATION, anim::linear, frame, |el, t| el.opacity(t));
        let own = focus.clone();
        let shade = div()
            .track_focus(focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => this.close_media_box(window, cx),
                    "enter" if own.is_focused(window) => this.take_media_box(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .occlude()
            .py(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(c("windowFg"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_media_box(window, cx)
            }))
            .child(frame)
            .children(anim::shield());
        anim::show_as("media-box-shade", anim::BOX_DURATION, anim::ease_out_circ, shade, |el, t| {
            el.bg(c("layerBg").opacity(t))
        })
        .into_any_element()
    }

    /// addExceptionButton: the chats that the switches are not for. They are
    /// kept as soon as their own box is.
    fn auto_exceptions(&self, source: usize, cx: &mut Context<Self>) -> Div {
        let (add, count) = [
            ("lng_media_auto_exceptions_add_users", "lng_media_auto_exceptions_users"),
            ("lng_media_auto_exceptions_add_groups", "lng_media_auto_exceptions_groups"),
            ("lng_media_auto_exceptions_add_channels", "lng_media_auto_exceptions_channels"),
        ][source];
        let rows = [(true, "lng_media_auto_always"), (false, "lng_media_auto_never")].map(|(always, name)| {
            let mut chats = options::forced(always);
            chats.retain(|id| self.chat(*id).is_some_and(|chat| options::source(chat.kind) == source));
            let value = if chats.is_empty() { t(add).to_string() } else { tn(count, chats.len() as i64, &[]) };
            // The name is whole, and what is beside it gives way.
            let value = div().min_w_0().truncate().text_color(c("windowActiveTextFg")).child(value);
            plain_row(name).child(div().flex_none().child(t(name))).child(value).on_click(cx.listener(move |this, _, window, cx| {
                let (people, groups) = chats.iter().partition(|id| **id > 0);
                let chosen = Exceptions { people, groups, ..Default::default() };
                this.choose_people(Purpose::Auto(source, always), chosen, window, cx)
            }))
        });
        div().child(gap()).child(head(t("lng_media_auto_exceptions"))).children(rows)
    }

    /// AutoDownloadBox: the switches of a kind of chats, and up to what size
    fn auto_box(&self, limits: Limits, cx: &mut Context<Self>) -> Div {
        let mut body = div().text_size(px(14.));
        for (at, Part { title, kinds, sized, usual }) in PARTS.into_iter().enumerate() {
            body = body.child(head(t(title)));
            for (kind, name) in kinds.iter().copied() {
                let on = limits[kind as usize] > 0;
                body = body.child(toggle(name, t(name), on).on_click(cx.listener(move |this, _, _, cx| {
                    this.media_box_choose(
                        |about| {
                            if let About::Auto(_, limits) = about {
                                limits[kind as usize] = match (on, sized.contains(&kind)) {
                                    (true, _) => 0,
                                    // A photo has no limit to choose.
                                    (false, false) => options::USUAL[0][Kind::Photo as usize],
                                    (false, true) => limit(limits, sized, usual),
                                }
                            }
                        },
                        cx,
                    )
                })));
            }
            let now = limit(&limits, sized, usual);
            let megabytes = format!("{now} {}", t("lng_size_megabytes"));
            let place = (0..STEPS).find(|index| step(*index) >= now).unwrap_or(STEPS - 1);
            let view = cx.entity().downgrade();
            let id = ["auto-files", "auto-play"][at];
            body = body
                .child(named(t("lng_media_size_limit"), tf("lng_media_size_up_to", &[("size", &megabytes)])))
                .child(line(id, place as f32 / (STEPS - 1) as f32, move |part, _, _, cx| {
                    let new = step((part * (STEPS - 1) as f32).round() as u32);
                    let _ = view.update(cx, |this, cx| {
                        this.media_box_choose(
                            |about| {
                                if let About::Auto(_, limits) = about {
                                    for kind in sized {
                                        let limit = &mut limits[*kind as usize];
                                        // ponytail: a limit without a switch that is on is not remembered.
                                        *limit = if *limit > 0 { new } else { 0 };
                                    }
                                }
                            },
                            cx,
                        )
                    });
                }));
        }
        body
    }

    /// DownloadPathBox: three places, and the folder of the third
    fn downloads_place_box(&self, place: &Place, cx: &mut Context<Self>) -> Div {
        let own = matches!(place, Place::Own(_));
        let pick = |id: &'static str, name: &'static str, on: bool, new: Place, cx: &mut Context<Self>| {
            choice(id, t(name), on).on_click(cx.listener(move |this, _, _, cx| {
                this.media_box_choose(|about| *about = About::Folder(new.clone()), cx)
            }))
        };
        div()
            .text_size(px(14.))
            .child(pick("path-usual", "own_download_path_usual", *place == Place::Usual, Place::Usual, cx))
            .child(pick("path-cache", "lng_download_path_temp_radio", *place == Place::Cache, Place::Cache, cx))
            .child(
                choice("path-own", t("lng_download_path_dir_radio"), own)
                    .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
            )
            .when_some(if let Place::Own(folder) = place { Some(folder.clone()) } else { None }, |el, folder| {
                let shown = SharedString::from(folder.to_string_lossy().into_owned());
                el.child(
                    div()
                        .id("path-choose")
                        .pl(px(56.))
                        .pr(px(24.))
                        .pb(px(8.))
                        .truncate()
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child(shown)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
                )
            })
    }

    /// The window of Windows for choosing a folder
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("lng_download_path_choose").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(folders))) = picked.await else { return };
            let Some(folder) = folders.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                this.media_box_choose(
                    |about| {
                        if let About::Folder(place) = about {
                            *place = Place::Own(folder);
                        }
                    },
                    cx,
                )
            });
        })
        .detach();
    }
}

/// The limit that a part of the box shows: the largest of its kinds that are on.
fn limit(limits: &Limits, sized: &[Kind], usual: u32) -> u32 {
    let largest = sized.iter().map(|kind| limits[*kind as usize]).max();
    largest.filter(|limit| *limit > 0).unwrap_or(usual)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_goes_in_larger_steps_the_larger_it_is() {
        let steps: Vec<u32> = (0..STEPS).map(step).collect();
        assert!(steps.windows(2).all(|two| two[0] < two[1]));
        assert_eq!((step(0), step(9), step(29), step(39), step(59)), (1, 10, 50, 100, 300));
        assert_eq!((step(69), step(79), step(STEPS - 1)), (500, 1000, 4000));
        // All kinds that play share the largest limit; with none on it is the usual one.
        assert_eq!(limit(&[8, 0, 0, 20, 50], PARTS[1].sized, 50), 50);
        assert_eq!(limit(&[8, 0, 0, 0, 0], PARTS[0].sized, 10), 10);
    }
}
