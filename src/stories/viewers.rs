//! Who has seen a story of the user: how many below it, and the list of them
//! over it with search and order. media_stories_recent_views.cpp

use crate::{
    kit::{
        anim, emoji,
        icons::icon,
        input::{InputEvent, TextInput},
        lang::{t, tn},
        scroll,
        shadow,
        theme::c,
    },
    messages::about::who,
    stories::{
        about::when,
        beside::{FIELD_TOP, Place},
        menu::Which,
        story::Layer,
    },
    telegram::{
        model::{self, ReactionKind},
        requests::reaction_kind,
    },
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, ScrollHandle, Window, div, prelude::*, px,
};
use tdlib_rs::{
    enums::{StoryInteractionType, StoryInteractions},
    functions,
};

/// storiesViewsMenu
const WIDTH: f32 = 240.;
const HIGH: f32 = 320.;
const PAGE: i32 = 50;

#[derive(Clone, Debug, PartialEq)]
enum What {
    Seen(Option<ReactionKind>),
    Forwarded,
    Reposted,
}

#[derive(Clone, Debug)]
struct Viewer {
    who: i64,
    date: i64,
    what: What,
}

/// The list of those who have seen a story, as far as it is loaded
#[derive(Clone)]
pub struct Viewers {
    find: Entity<TextInput>,
    list: Vec<Viewer>,
    /// Where the next page begins, nothing after the last one
    next: Option<String>,
    loading: bool,
    /// Those with a reaction come first, not the latest ones
    reacted_first: bool,
    /// Answers to an earlier question are dropped.
    number: u64,
    scroll: ScrollHandle,
}

/// What a made-up story of the user has been through
fn demo(query: &str, reacted_first: bool, name: impl Fn(i64) -> String) -> Vec<Viewer> {
    let heart = |emoji: &str| What::Seen(Some(ReactionKind::Emoji(emoji.into())));
    let seen = [
        (3, 4, heart("❤")),
        (120, 9, What::Seen(None)),
        (13, 15, heart("🔥")),
        (55, 22, What::Forwarded),
        (110, 31, What::Seen(None)),
        (111, 44, What::Reposted),
        (112, 58, heart("👍")),
        (113, 75, What::Seen(None)),
        (114, 90, What::Seen(None)),
    ];
    let now = model::now();
    let mut list: Vec<Viewer> = seen
        .into_iter()
        .map(|(who, ago, what)| Viewer { who, date: now - ago * 60, what })
        .filter(|viewer| !name(viewer.who).is_empty() && name(viewer.who).to_lowercase().contains(&query.to_lowercase()))
        .collect();
    if reacted_first {
        list.sort_by_key(|viewer| matches!(viewer.what, What::Seen(None)));
    }
    list
}

impl Rustgram {
    /// Opens the list over the counter, or closes it.
    fn story_viewers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        if watching.layer == Layer::Viewers {
            return self.story_open(Layer::None, cx);
        }
        let find = cx.new(|cx| TextInput::new(t("lng_participant_filter"), cx));
        cx.subscribe_in(&find, window, |this, _, event, _, cx| {
            if let InputEvent::Changed = event {
                this.story_viewers_ask(cx);
            }
        })
        .detach();
        let viewers = Viewers {
            find,
            list: Vec::new(),
            next: None,
            loading: false,
            reacted_first: true,
            number: 0,
            scroll: ScrollHandle::new(),
        };
        if let Some(watching) = &mut self.story {
            watching.viewers = Some(viewers);
        }
        self.story_open(Layer::Viewers, cx);
        self.story_viewers_ask(cx);
    }

    /// Asks for the list from its beginning.
    fn story_viewers_ask(&mut self, cx: &mut Context<Self>) {
        let Some(viewers) = self.story.as_mut().and_then(|watching| watching.viewers.as_mut()) else { return };
        // No other list has this number, not even that of another story.
        self.tales.count += 1;
        viewers.number = self.tales.count;
        (viewers.next, viewers.loading) = (Some(String::new()), false);
        viewers.scroll.set_offset(gpui::Point::default());
        self.story_viewers_more(cx);
    }

    /// Asks for the next page of the list.
    fn story_viewers_more(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        let (chat, story) = watching.now();
        let Some(viewers) = watching.viewers.as_mut().filter(|viewers| !viewers.loading) else { return };
        let Some(offset) = viewers.next.clone() else { return };
        let (number, first, reacted) = (viewers.number, offset.is_empty(), viewers.reacted_first);
        let query = viewers.find.read(cx).text().trim().to_string();
        let own = chat == self.me;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let found = demo(&query, reacted, |id| self.chat_name(id));
            return self.story_viewers_got(number, true, found, None, cx);
        };
        viewers.loading = true;
        cx.spawn(async move |this, cx| {
            let found = match own {
                true => {
                    functions::get_story_interactions(story, query, false, false, reacted, offset, PAGE, client).await
                }
                false => {
                    functions::get_chat_story_interactions(chat, story, None, reacted, offset, PAGE, client).await
                }
            };
            let (list, next) = match found {
                Ok(StoryInteractions::StoryInteractions(found)) => {
                    let viewer = |one: tdlib_rs::types::StoryInteraction| Viewer {
                        who: who(&one.actor_id),
                        date: one.interaction_date as i64,
                        what: match one.r#type {
                            StoryInteractionType::View(view) => {
                                What::Seen(view.chosen_reaction_type.as_ref().map(reaction_kind))
                            }
                            StoryInteractionType::Forward(_) => What::Forwarded,
                            StoryInteractionType::Repost(_) => What::Reposted,
                        },
                    };
                    (found.interactions.into_iter().map(viewer).collect(), found.next_offset)
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    (Vec::new(), String::new())
                }
            };
            let next = Some(next).filter(|next| !next.is_empty());
            let _ = this.update(cx, |this, cx| this.story_viewers_got(number, first, list, next, cx));
        })
        .detach();
    }

    fn story_viewers_got(
        &mut self,
        number: u64,
        first: bool,
        found: Vec<Viewer>,
        next: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let kinds = found.iter().filter_map(|viewer| match &viewer.what {
            What::Seen(kind) => kind.clone(),
            _ => None,
        });
        let kinds: Vec<_> = kinds.map(|kind| model::Reaction { kind, count: 0, chosen: false }).collect();
        self.want_custom(&kinds, cx);
        let Some(viewers) = self.story.as_mut().and_then(|watching| watching.viewers.as_mut()) else { return };
        if viewers.number != number {
            return;
        }
        if first {
            viewers.list.clear();
        }
        viewers.list.extend(found);
        (viewers.next, viewers.loading) = (next, false);
        cx.notify();
    }

    /// Loads more of the list when its end comes near. Called with every step
    /// of the time of the story.
    pub fn story_viewers_step(&mut self, cx: &mut Context<Self>) {
        let watching = self.story.as_ref().filter(|watching| watching.layer == Layer::Viewers);
        let near = watching.and_then(|watching| watching.viewers.as_ref()).is_some_and(|viewers| {
            let left = viewers.scroll.max_offset().y + viewers.scroll.offset().y;
            viewers.next.is_some() && !viewers.loading && left < px(HIGH)
        });
        if near {
            self.story_viewers_more(cx);
        }
    }

    /// How many have seen the story, below it, and the list when it is open
    pub fn story_seen(&self, place: &Place, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        watching.story()?;
        let about = self.story_about()?;
        let seen = about.seen.clone().unwrap_or_default();
        let white = c("groupCallMembersFg");
        // storiesWhoViewed: photos of 24 that lie 9 over each other, with 4 around them
        let people = seen.people.iter().take(3).enumerate().map(|(at, id)| {
            let photo = self.chat(*id).and_then(|chat| chat.photo.clone());
            div()
                .flex_none()
                .size(px(28.))
                .rounded_full()
                .bg(gpui::black())
                .p(px(2.))
                .when(at > 0, |el| el.ml(px(-13.)))
                .child(avatar(*id, &self.chat_name(*id), photo.as_ref(), 24.))
        });
        let people: Vec<_> = people.collect();
        let words = if seen.views > 0 { tn("lng_stories_views", seen.views as i64, &[]) } else { t("lng_stories_no_views").into() };
        let counter = div()
            .id("story-seen")
            .h(px(42.))
            .px(px(14.))
            .rounded(px(21.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_color(white)
            .children((!people.is_empty()).then(|| div().flex().children(people)))
            .child(words)
            .when(seen.liked > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .child(emoji::text("❤"))
                        .child(seen.liked.to_string()),
                )
            })
            .when(seen.passed > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .child(icon("mediaview_mini_repost", white, scale))
                        .child(seen.passed.to_string()),
                )
            })
            .when(seen.views > 0 && about.may.views, |el| {
                el.cursor_pointer().hover(|s| s.bg(c("groupCallMembersBg"))).on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.story_viewers(window, cx)
                }))
            });
        let list = watching.viewers.as_ref().filter(|_| watching.layer == Layer::Viewers);
        let list = list.map(|viewers| self.story_viewer_list(viewers, scale, cx));
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(place.top + place.h + FIELD_TOP))
                .flex()
                .justify_center()
                .child(div().relative().flex().justify_center().child(counter).children(list))
                .into_any_element(),
        )
    }

    fn story_viewer_list(&self, viewers: &Viewers, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let gray = c("groupCallMemberNotJoinedStatus");
        let rows = viewers.list.iter().enumerate().map(|(at, viewer)| {
            let id = viewer.who;
            let name = self.chat_name(id);
            let photo = self.chat(id).and_then(|chat| chat.photo.clone());
            let (mark, end) = match &viewer.what {
                What::Seen(kind) => ("menu_read_ticks_s", kind.as_ref().and_then(|kind| self.reaction_icon(kind, 20., false, scale))),
                What::Forwarded | What::Reposted => ("mediaview_mini_repost", None),
            };
            div()
                .id(("story-viewer", at))
                .relative()
                .h(px(48.))
                .pl(px(54.))
                .pr(px(17.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("groupCallMenuBgOver")))
                .child(avatar(id, &name, photo.as_ref(), 34.).absolute().left(px(11.)).top(px(7.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.))
                                .text_size(px(12.))
                                .text_color(gray)
                                .child(icon(mark, gray, scale).flex_none())
                                .child(div().truncate().child(when(viewer.date, false))),
                        ),
                )
                .children(end)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.albums.menu = Some((Which::Viewer(id), event.position));
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_story(window, cx);
                    this.open_peer(id, window, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let order = div()
            .id("story-viewers-order")
            .flex_none()
            .size(px(28.))
            .rounded(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(c("groupCallMenuBgOver")))
            .child(icon("menu_read_reactions", if viewers.reacted_first { c("groupCallActiveFg") } else { gray }, scale))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(viewers) = this.story.as_mut().and_then(|watching| watching.viewers.as_mut()) {
                    viewers.reacted_first = !viewers.reacted_first;
                }
                this.story_viewers_ask(cx);
            }));
        let order = crate::kit::tooltip::tip(order, t(if viewers.reacted_first { "own_story_recent_first" } else { "own_story_reacted_first" }));
        let top: Div = div()
            .flex_none()
            .h(px(40.))
            .pl(px(17.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().overflow_hidden().child(viewers.find.clone()))
            .child(order);
        let none = (rows.is_empty() && !viewers.loading).then(|| {
            div().py(px(14.)).text_center().text_color(gray).child(t("lng_blocked_list_not_found"))
        });
        let list = div().id("story-viewers-list").max_h(px(HIGH - 40.)).overflow_y_scroll().track_scroll(&viewers.scroll);
        let list = div().relative().child(list.children(rows).children(none)).child(scroll::bar(&viewers.scroll));
        let body = div()
            .id("story-viewers")
            .absolute()
            .bottom(px(50.))
            .w(px(WIDTH))
            .rounded(px(7.))
            .shadow(shadow::menu())
            .overflow_hidden()
            .pb(px(4.))
            .bg(c("groupCallMenuBg"))
            .text_color(c("groupCallMembersFg"))
            .occlude()
            .child(top)
            .child(list)
            .children(anim::shield());
        anim::show("story-viewers-in", 150, body, |el, t| el.opacity(t)).into_any_element()
    }
}
