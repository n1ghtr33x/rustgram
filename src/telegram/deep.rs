//! Links to other things inside Telegram than chats and messages: sticker sets,
//! stories, contacts, texts to share, votes for channels and pages of the program.

use crate::kit::lang::say;
use crate::{
    kit::boxes::Dialog,
    kit::lang::t,
    settings::account::{Step, keep_account},
    telegram::requests::wait_for_chat,
    ui::Rustgram,
    telegram::written::Written,
};
use gpui::{AsyncWindowContext, Context, WeakEntity, Window};
use tdlib_rs::{
    enums::{self, InternalLinkType as Kind},
    functions, types,
};

/// What a link leads to, once Telegram has been asked about it
enum Place {
    Set(types::StickerSet),
    Story(i64, i32),
    Chat { chat: i64, text: Written },
    Person { user: i64, text: Written, profile: bool },
    Profile(i64),
    Boosts(i64),
    Letters(i64),
    Text(Written),
    Article(String),
    Settings(Option<enums::SettingsSection>),
    /// So many stars are needed for something
    Stars(i64),
    Saved,
    Contacts,
    Calls,
    Group { channel: bool },
    Me,
    Premium,
    GiftCode(String),
    Language(String),
    Wallpaper(String),
    /// A collectible gift, by its name
    Gift(String),
    /// A gift that is sold by auction
    Auction(String),
    /// What Telegram, or nobody here, can do with it
    Told(String),
    /// The account is to be kept, or a code for that has come.
    Keep(Step),
    LoginCode(String),
    /// Nothing that can be shown here
    Unknown,
}

fn plain(text: String) -> Written {
    Written::new(text, &[])
}

async fn public(name: String, client: i32) -> Result<i64, types::Error> {
    let enums::Chat::Chat(chat) = functions::search_public_chat(name, client).await?;
    Ok(chat.id)
}

async fn place(kind: Kind, client: i32) -> Result<Place, types::Error> {
    Ok(match kind {
        Kind::StickerSet(link) => {
            let enums::StickerSet::StickerSet(set) =
                functions::search_sticker_set(link.sticker_set_name, false, client).await?;
            Place::Set(set)
        }
        Kind::Story(link) => {
            Place::Story(public(link.story_poster_username, client).await?, link.story_id)
        }
        Kind::StoryAlbum(link) => {
            Place::Profile(public(link.story_album_owner_username, client).await?)
        }
        Kind::BusinessChat(link) => {
            let enums::BusinessChatLinkInfo::BusinessChatLinkInfo(info) =
                functions::get_business_chat_link_info(link.link_name, client).await?;
            Place::Chat { chat: info.chat_id, text: Written::read(&info.text) }
        }
        Kind::PublicChat(link) => {
            let chat = public(link.chat_username, client).await?;
            match link.open_profile {
                true => Place::Profile(chat),
                false => Place::Chat { chat, text: plain(link.draft_text) },
            }
        }
        Kind::UserPhoneNumber(link) => {
            let enums::User::User(user) =
                functions::search_user_by_phone_number(link.phone_number, false, client).await?;
            let text = plain(link.draft_text);
            Place::Person { user: user.id, text, profile: link.open_profile }
        }
        Kind::UserToken(link) => {
            let enums::User::User(user) =
                functions::search_user_by_token(link.token, client).await?;
            Place::Person { user: user.id, text: Written::default(), profile: true }
        }
        Kind::ChatBoost(link) => {
            let enums::ChatBoostLinkInfo::ChatBoostLinkInfo(info) =
                functions::get_chat_boost_link_info(link.url, client).await?;
            match info.chat_id {
                0 => Place::Unknown,
                chat => Place::Boosts(chat),
            }
        }
        Kind::DirectMessagesChat(link) => {
            Place::Letters(public(link.channel_username, client).await?)
        }
        Kind::MessageDraft(link) => Place::Text(Written::read(&link.text)),
        Kind::InstantView(link) => Place::Article(link.url),
        Kind::Settings(link) => Place::Settings(link.section),
        Kind::PremiumFeaturesPage(_) => Place::Premium,
        Kind::PremiumGiftCode(link) => Place::GiftCode(link.code),
        Kind::StarPurchase(link) => Place::Stars(link.star_count),
        Kind::SavedMessages => Place::Saved,
        Kind::ContactsPage(_) | Kind::NewPrivateChat => Place::Contacts,
        Kind::CallsPage(_) => Place::Calls,
        Kind::NewGroupChat => Place::Group { channel: false },
        Kind::NewChannelChat => Place::Group { channel: true },
        Kind::MyProfilePage(_) => Place::Me,
        Kind::LanguagePack(link) => Place::Language(link.language_pack_id),
        Kind::Background(link) => Place::Wallpaper(link.background_name),
        Kind::UpgradedGift(link) => Place::Gift(link.name),
        Kind::GiftAuction(link) => Place::Auction(link.auction_id),
        Kind::PhoneNumberConfirmation(link) => match keep_account(link, client).await? {
            Some(step) => Place::Keep(step),
            None => Place::Told(t("lng_confirm_phone_link_invalid").into()),
        },
        Kind::AuthenticationCode(link) => Place::LoginCode(link.code),
        // internalLinkTypeTheme: «TDLib has no theme support yet»
        Kind::Theme(_) => Place::Told(t("own_link_theme").into()),
        // HandleUnknown: Telegram knows what to say about links that came later.
        Kind::UnknownDeepLink(link) => match functions::get_deep_link_info(link.link, client).await {
            Ok(enums::DeepLinkInfo::DeepLinkInfo(info)) => Place::Told(info.text.text),
            Err(_) => Place::Unknown,
        },
        _ => Place::Unknown,
    })
}

/// What to say instead of an error
fn trouble(message: &str) -> String {
    match message {
        "STICKERSET_INVALID" => t("own_there_is_no_such_sticker").into(),
        "USERNAME_NOT_OCCUPIED" | "USERNAME_INVALID" => t("own_there_is_nobody_with").into(),
        "Not Found" | "PHONE_NOT_OCCUPIED" => t("own_nothing_found").into(),
        other => say("own_could_not_open_the_link", &[("other", &other)]),
    }
}

/// Follows a link that `open_telegram_link` has nothing special for.
pub async fn follow(
    this: &WeakEntity<Rustgram>,
    kind: Kind,
    url: String,
    client: i32,
    cx: &mut AsyncWindowContext,
) {
    let found = match place(kind, client).await {
        Ok(found) => found,
        Err(error) => {
            eprintln!("TDLib: {} {}", error.code, error.message);
            let text = trouble(&error.message);
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
            return;
        }
    };
    let chat = match &found {
        Place::Chat { chat, .. } | Place::Story(chat, _) | Place::Letters(chat) => Some(*chat),
        Place::Profile(chat) | Place::Boosts(chat) => Some(*chat),
        _ => None,
    };
    if let Some(chat) = chat
        && !wait_for_chat(this, chat, cx).await
    {
        let text = t("own_this_chat_is_not").to_string();
        let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        return;
    }
    let _ = this.update_in(cx, |this, window, cx| this.arrive(found, url, window, cx));
}

impl Rustgram {
    fn arrive(&mut self, place: Place, url: String, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Set(set) => self.present_set(set, window, cx),
            Place::Story(chat, story) => self.watch_shared((chat, story), window, cx),
            Place::Chat { chat, text } => self.open_with(chat, &text, window, cx),
            Place::Person { user, profile: true, .. } => self.open_profile(user, cx),
            Place::Person { user, text, .. } => self.write_person(user, text, window, cx),
            Place::Profile(chat) => self.open_profile(chat, cx),
            Place::Boosts(chat) => self.ask_boosts(chat, window, cx),
            Place::Letters(chat) => match self.letters.to(chat) {
                Some(_) => self.write_channel(chat, window, cx),
                None => {
                    self.section_forward();
                    self.open(chat, window, cx)
                }
            },
            Place::Text(text) => self.ask(Dialog::SendText(text), window, cx),
            Place::Article(url) => self.open_article(url, window, cx),
            Place::Settings(section) => self.open_settings_link(section, window, cx),
            Place::Stars(count) => self.star_top_up_link(count, window, cx),
            Place::Premium => self.premium_page(window, cx),
            Place::GiftCode(slug) => self.premium_code(slug, window, cx),
            Place::Saved => {
                self.section_forward();
                self.write_to(self.me, window, cx)
            }
            Place::Contacts => self.ask_contacts(window, cx),
            Place::Calls => self.ask_calls(window, cx),
            Place::Group { channel } => self.ask_making(channel, window, cx),
            Place::Me => self.open_profile(self.me, cx),
            Place::Language(pack) => self.interface_ask(pack, window, cx),
            Place::Wallpaper(name) => self.wallpaper_show(name, window, cx),
            Place::Gift(name) => self.gift_open_link(name, window, cx),
            Place::Auction(id) => self.gift_auction(id, 0, true, window, cx),
            Place::Keep(step) => self.ask_form(step, window, cx),
            Place::LoginCode(code) => self.code_came(&code, window, cx),
            Place::Told(text) => self.ask(Dialog::Notice(text), window, cx),
            Place::Unknown => match crate::messages::interact::web_address(&url) {
                // Pages of Telegram's site and what is not supported here
                Some(url) => self.ask(Dialog::Open(url), window, cx),
                None => self.notify_user(t("own_such_links_are_not_supported").into(), cx),
            },
        }
    }

    /// Made-up chats have no Telegram that would tell what a link means, so
    /// they know a few kinds: those that ask the user something.
    pub fn open_demo_link(&mut self, url: String, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (path, query) = crate::app::outside::parts(&url);
        let said = |name: &str| {
            let found = query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name);
            found.map_or("", |(_, value)| value).to_string()
        };
        let (path, last) = path.split_once('/').unwrap_or((path, ""));
        let either = |value: String| if last.is_empty() { value } else { last.into() };
        let kind = match path {
            "proxy" | "socks" => {
                let r#type = enums::ProxyType::Mtproto(types::ProxyTypeMtproto { secret: said("secret") });
                let proxy = types::Proxy { server: said("server"), port: said("port").parse().unwrap_or(0), r#type };
                return self.ask(Dialog::UseProxy(proxy.into()), window, cx);
            }
            "join" | "joinchat" => {
                return self.demo_invite(either(said("invite")), window, cx);
            }
            "stars_topup" => Kind::StarPurchase(types::InternalLinkTypeStarPurchase {
                star_count: said("balance").parse().unwrap_or(1),
                purpose: said("purpose"),
            }),
            "stars" | "ton" => {
                let stars = types::SettingsSectionMyStars { subsection: last.into() };
                let section = if path == "ton" {
                    enums::SettingsSection::MyToncoins
                } else {
                    enums::SettingsSection::MyStars(stars)
                };
                Kind::Settings(types::InternalLinkTypeSettings { section: Some(section) })
            }
            "premium_offer" => Kind::PremiumFeaturesPage(types::InternalLinkTypePremiumFeaturesPage { referrer: said("ref") }),
            "giftcode" => Kind::PremiumGiftCode(types::InternalLinkTypePremiumGiftCode { code: either(said("slug")) }),
            "setlanguage" => Kind::LanguagePack(types::InternalLinkTypeLanguagePack { language_pack_id: either(said("lang")) }),
            "bg" => Kind::Background(types::InternalLinkTypeBackground { background_name: either(said("slug")) }),
            "nft" => Kind::UpgradedGift(types::InternalLinkTypeUpgradedGift { name: either(said("slug")) }),
            "login" => Kind::AuthenticationCode(types::InternalLinkTypeAuthenticationCode { code: said("code") }),
            "confirmphone" => {
                let step = Step::PhoneCode { phone: format!("+{}", said("phone")), how: String::new(), keep: true };
                return self.ask_form(step, window, cx);
            }
            "addtheme" => Kind::Theme(types::InternalLinkTypeTheme { theme_name: either(said("slug")) }),
            "resolve" if query.contains("startapp") => {
                return self.open_app_link(said("domain"), None, said("startapp"), hidden, window, cx);
            }
            _ => return self.notify_user("В примере ссылки на чаты не открываются".into(), cx),
        };
        // None of these kinds asks Telegram.
        cx.spawn_in(window, async move |this, cx| follow(&this, kind, url, 0, cx).await).detach();
    }

    fn write_person(
        &mut self,
        user: i64,
        text: Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        cx.spawn_in(window, async move |this, cx| {
            match functions::create_private_chat(user, false, client).await {
                Ok(enums::Chat::Chat(chat)) => {
                    if wait_for_chat(&this, chat.id, cx).await {
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.open_with(chat.id, &text, window, cx)
                        });
                    }
                }
                Err(error) => {
                    let text = trouble(&error.message);
                    let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                }
            }
        })
        .detach();
    }

    /// Opens a chat with a text ready to be sent. What was typed there before stays.
    pub fn open_with(&mut self, chat: i64, text: &Written, window: &mut Window, cx: &mut Context<Self>) {
        let again = text.clone();
        if self.selected != Some(chat)
            && self.record_first(window, cx, move |this, window, cx| this.open_with(chat, &again, window, cx))
        {
            return;
        }
        self.section_forward();
        self.open(chat, window, cx);
        if text.text.is_empty() {
            return;
        }
        let text = text.clone();
        let put = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let free = this.selected == Some(chat)
                && this.can_write()
                && this.composer.read(cx).text().trim().is_empty();
            if !free {
                return this.notify_user(t("own_the_field_already_has").into(), cx);
            }
            this.composer.update(cx, |field, cx| field.put(&text, cx));
        };
        self.room_then(put, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_pages_need_no_answer() {
        let mut waker = std::task::Context::from_waker(std::task::Waker::noop());
        let mut now = |kind| match std::pin::pin!(place(kind, 0)).poll(&mut waker) {
            std::task::Poll::Ready(found) => found.unwrap(),
            std::task::Poll::Pending => panic!("asked Telegram"),
        };
        let text = types::FormattedText { text: "https://rust-lang.org".into(), entities: vec![] };
        let link = types::InternalLinkTypeMessageDraft { text, contains_link: true };
        assert!(matches!(now(Kind::MessageDraft(link)), Place::Text(text) if &*text.text == "https://rust-lang.org"));
        assert!(matches!(now(Kind::SavedMessages), Place::Saved));
        assert!(matches!(now(Kind::NewChannelChat), Place::Group { channel: true }));
        let link = types::InternalLinkTypeStarPurchase { star_count: 50, purpose: "subs".into() };
        assert!(matches!(now(Kind::StarPurchase(link)), Place::Stars(50)));
        assert!(matches!(now(Kind::RestorePurchases), Place::Unknown));
        let link = types::InternalLinkTypeUpgradedGift { name: "SpaceCat-7".into() };
        assert!(matches!(now(Kind::UpgradedGift(link)), Place::Gift(name) if name == "SpaceCat-7"));
        let link = types::InternalLinkTypeTheme { theme_name: "night".into() };
        assert!(matches!(now(Kind::Theme(link)), Place::Told(text) if !text.is_empty()));
        let link = types::InternalLinkTypeLanguagePack { language_pack_id: "en".into() };
        assert!(matches!(now(Kind::LanguagePack(link)), Place::Language(pack) if pack == "en"));
    }
}
