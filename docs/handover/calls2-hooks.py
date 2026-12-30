# The edits in the files of others; run on a clean tree, then `git diff` is the patch.
from sub import *
sub('src/chats/chat_menu.rs',
("""            items.push(menu_item("chat-room", "menu_video_chat", label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.ask(Dialog::StartRoom { chat: id }, window, cx),
            )));
""", """            items.push(menu_item("chat-room", "menu_video_chat", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.press_room_button(id, window, cx)
                },
            )));
"""),
)
sub('src/people/actions.rs',
("""            Act::VideoChat | Act::LiveStream if self.chat(peer).is_some_and(|chat| chat.room != 0) => {
                self.join_room(peer, cx)
            }
            Act::VideoChat | Act::LiveStream => self.ask(Dialog::StartRoom { chat: peer }, window, cx),
""", """            Act::VideoChat | Act::LiveStream => self.press_room_button(peer, window, cx),
"""),
)
sub('src/messages/taps.rs',
("""    pub stars: i32,
    problems: Vec<usize>,
}
""", """    pub stars: i32,
    problems: Vec<usize>,
    /// There is none until the box knows its window.
    comment: Option<Entity<TextInput>>,
}
"""),
("""        let (problems, stars) = (rating.told(), rating.stars);
        let request =
            functions::send_call_rating(rating.call, stars, String::new(), problems, client);
""", """        let (problems, stars) = (rating.told(), rating.stars);
        // RateCallBox::send: only of a bad call something is said.
        let comment = rating.comment.filter(|_| stars < 5).map(|field| field.read(cx).text().trim().to_string());
        let request =
            functions::send_call_rating(rating.call, stars, comment.unwrap_or_default(), problems, client);
"""),
("""                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(rating) = this.rating() {
                        rating.stars = star;
                    }
                    cx.notify();
                }))
""", """                .on_click(cx.listener(move |this, _, window, cx| {
                    let known = this.rating().is_none_or(|rating| rating.comment.is_some());
                    let field = (!known).then(|| this.box_field(t("lng_call_rate_comment"), "", window, cx));
                    if let Some(rating) = this.rating() {
                        rating.stars = star;
                        rating.comment = field.or(rating.comment.take());
                    }
                    cx.notify();
                }))
"""),
("""            .children(problems)
    }
""", """            .children(problems)
            .children(rating.comment.as_ref().filter(|_| (1..5).contains(&rating.stars)).map(crate::kit::field::field))
    }
"""),
)
sub('src/kit/boxes.rs',
("""            || self.boxes.under.iter().any(|(under, _)| matches!(under, Dialog::Story(_)));
""", """            || self.boxes.under.iter().any(|(under, _)| matches!(under, Dialog::Story(_) | Dialog::Calls(_)));
"""),
)
sub('src/messages/taps.rs',
("""    kit::icons::icon,
""", """    kit::icons::icon,
    kit::input::TextInput,
"""),
("use gpui::{AnyElement, Context, Div, Window,", "use gpui::{AnyElement, Context, Div, Entity, Window,"),
)
sub('src/telegram/requests.rs',
("""                // The strip under its head offers to join.
                Ok(InternalLinkType::VideoChat(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_public(link.chat_username, None, window, cx)
                    });
                }
""", """                // With a hash the user may speak there; the box asks first.
                Ok(InternalLinkType::VideoChat(link)) => {
                    let name = link.chat_username.clone();
                    let _ = this.update_in(cx, |this, window, cx| this.open_public(name, None, window, cx));
                    let found = functions::search_public_chat(link.chat_username, client).await;
                    let Ok(enums::Chat::Chat(chat)) = found else { return };
                    // The chat comes first, and then what is known of its video chat.
                    for _ in 0..100 {
                        let known = this.update(cx, |this, _| this.room_of(chat.id).is_some());
                        if known.unwrap_or(true) {
                            break;
                        }
                        cx.background_executor().timer(Duration::from_millis(50)).await;
                    }
                    let _ = this.update(cx, |this, cx| this.room_by_link(chat.id, link.invite_hash, cx));
                }
"""),
)
sub('src/calls/group_call.rs',
("""    pub fn join_link_call(&mut self, way: InputGroupCall,""", """    /// A link has led to the video chat: joinConfirm, JoinConfirm::Always.
    pub fn room_by_link(&mut self, chat: i64, hash: String, cx: &mut Context<Self>) {
        if self.room_of(chat).is_none() {
            return;
        }
        let key = match self.room_in_channel(chat) {
            true => "lng_group_call_join_confirm_channel",
            false => "lng_group_call_join_confirm",
        };
        let words = tf(key, &[("chat", &self.chat_name(chat))]);
        self.call_sure("", words, t("lng_group_call_join"), "lightButtonFg", move |this, cx| {
            this.calling.hash = (chat, hash.clone());
            this.join_room(chat, cx)
        }, cx);
    }

    pub fn join_link_call(&mut self, way: InputGroupCall,"""),
("""            let who = Some(group.who).filter(|who| *who != self.me).map(sender_of);
""", """            let who = Some(group.who).filter(|who| *who != self.me).map(sender_of);
            let hash = Some(&self.calling.hash).filter(|(chat, _)| *chat == group.chat);
            let hash = hash.map(|(_, hash)| hash.clone()).unwrap_or_default();
"""),
("functions::join_video_chat(room, who, parameters, String::new(), client)", "functions::join_video_chat(room, who, parameters, hash, client)"),
)
sub('src/calls/mod.rs',
("""    carried: Option<Carried>,
    own: Own,
""", """    carried: Option<Carried>,
    /// What a link to the video chat of a chat has with it
    hash: (i64, String),
"""),
("""        self.watch_talk_key(cx);
        cx.notify();
""", """        self.watch_talk_key(cx);
        self.layout.save();
        cx.notify();
"""),
("""impl crate::ui::Rustgram {
    /// The microphone""", """impl Own {
    /// Takes one line of the settings, if it is about calls.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        match name {
            "call_devices" => self.apart = value == "own",
            "call_microphone" => self.microphone = Some(value.into()),
            "call_speaker" => self.speaker = Some(value.into()),
            "talk_key" => {
                let mut numbers = value.split_whitespace().map(|number| number.parse::<u16>().unwrap_or(0));
                self.talk.on = numbers.next() == Some(1);
                self.talk.delay = numbers.next().map_or(20, |delay| delay.min(2000).into());
                self.talk.keys = numbers.filter(|key| (1..255).contains(key)).collect();
            }
            _ => return false,
        }
        true
    }

    pub fn text(&self) -> String {
        let device = |name: &str, id: &Option<String>| id.as_ref().map(|id| format!("{name} = {id}\\n")).unwrap_or_default();
        let apart = if self.apart { "call_devices = own\\n" } else { "" };
        let talk = &self.talk;
        let keys: String = talk.keys.iter().map(|key| format!(" {key}")).collect();
        let talk = match *talk == Default::default() {
            true => String::new(),
            false => format!("talk_key = {} {}{keys}\\n", talk.on as u8, talk.delay),
        };
        device("call_microphone", &self.microphone) + &device("call_speaker", &self.speaker) + apart + &talk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_for_calls_is_remembered() {
        let talk = talk_key::Talk { on: true, keys: vec![0x11, 0x77], delay: 250 };
        let own = Own { apart: true, microphone: Some("{0}.{a b}".into()), speaker: None, talk };
        for own in [own, Own::default()] {
            let mut read = Own::default();
            let text = own.text();
            let lines = text.lines().filter_map(|line| line.split_once('='));
            assert!(lines.into_iter().all(|(name, value)| read.read(name.trim(), value.trim())));
            assert_eq!(read, own);
        }
        assert!(!Own::default().read("speaker", "x"));
    }
}

impl crate::ui::Rustgram {
    /// The microphone"""),
)
sub('src/app/layout.rs',
("""    pub speaker: Option<String>,
""", """    pub speaker: Option<String>,
    /// The devices of calls, and the key that is held to speak in them
    pub calls: crate::calls::Own,
"""),
("""                (name, value) if layout.place.read(name, value) => {}
""", """                (name, value) if layout.place.read(name, value) || layout.calls.read(name, value) => {}
"""),
("""            + &device("speaker", &self.speaker)
""", """            + &device("speaker", &self.speaker)
            + &self.calls.text()
"""),
)

import re
W=''  # run from the root of the repository
for name in ('mod','call','talk_key'):
    path=W+f'src/calls/{name}.rs'
    text=open(path,encoding='utf-8',newline='').read()
    text=text.replace('self.calling.own','self.layout.calls').replace('this.calling.own','this.layout.calls')
    open(path,'w',encoding='utf-8',newline='').write(text)
