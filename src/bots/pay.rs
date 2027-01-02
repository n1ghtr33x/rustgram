//! Paying bots. The user always sees who gets how much and presses the button.
//! A card is entered on the page of its provider, or for the two providers
//! without a page in `stars/card.rs`. payments/payments_form.cpp and
//! payments/ui/*.cpp

pub use crate::stars::sheet::Bill;
use crate::{
    bots::webapp::{Kind, Pending, theme},
    bots::webview,
    kit::{
        boxes::{Dialog, checkbox},
        emoji,
        field::field,
        icons::icon,
        input::{InputEvent, TextInput},
        lang::{say, t, tf, tn},
        scroll,
        theme::c,
    },
    messages::reactions::pixels,
    premium::create::Ended,
    stars::{
        STAR,
        amount::grouped,
        card::{self, Taker, Wrong},
        media::media_words,
        sheet::{self, Page, Spend, Then, Verdict, What},
    },
    telegram::{
        model::{self, Media},
        td::photo_media,
    },
    ui::{Rustgram, key_stop},
};
use gpui::{
    Context, Div, Entity, FontWeight, SharedString, Stateful, Window, div, prelude::*, px,
};
use serde_json::json;
use tdlib_rs::{
    enums::{
        self, InputCredentials, InputInvoice, MessageContent, PaymentFormType, PaymentReceiptType, PaymentResult,
        TelegramPaymentPurpose,
    },
    functions, types,
};

/// For how long the password counts after it was entered: kPasswordPeriod
const PASSWORD: i32 = 15 * 60;

/// How something can be paid
#[derive(Clone)]
enum Way {
    /// A card that Telegram keeps. It takes the password.
    Saved { id: String, title: String },
    /// A page that asks for a card
    Site { title: String, url: String },
    Own(Taker),
}

impl Way {
    fn title(&self) -> &str {
        match self {
            Self::Saved { title, .. } | Self::Site { title, .. } => title,
            Self::Own(_) => t("own_bank_card"),
        }
    }
}

/// What the box asks right now
#[derive(Clone)]
enum Step {
    Bill,
    /// The name, the contacts and the address, as many as are asked for
    Info(Vec<(Asked, Entity<TextInput>)>),
    Shipping,
    Tip(Entity<TextInput>),
    Ways,
    Card(CardFields),
    Password(Entity<TextInput>),
    Warning,
}

#[derive(Clone)]
struct CardFields {
    number: Entity<TextInput>,
    date: Entity<TextInput>,
    cvc: Entity<TextInput>,
    /// The country, the postcode and the name on the card
    more: Vec<(Asked, Entity<TextInput>)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Name,
    Email,
    Phone,
    Street,
    Street2,
    City,
    State,
    Country,
    Postcode,
}

const ADDRESS: [Asked; 6] =
    [Asked::Street, Asked::Street2, Asked::City, Asked::State, Asked::Country, Asked::Postcode];

impl Asked {
    fn words(self) -> &'static str {
        t(match self {
            Self::Name => "lng_payments_info_name",
            Self::Email => "lng_payments_info_email",
            Self::Phone => "lng_payments_info_phone",
            Self::Street => "lng_payments_address_street1",
            Self::Street2 => "lng_payments_address_street2",
            Self::City => "lng_payments_address_city",
            Self::State => "lng_payments_address_state",
            Self::Country => "lng_payments_address_country",
            Self::Postcode => "lng_payments_address_postcode",
        })
    }

    /// The field that Telegram has not accepted
    fn wrong(error: &str) -> Option<Self> {
        Some(match error {
            "REQ_INFO_NAME_INVALID" => Self::Name,
            "REQ_INFO_EMAIL_INVALID" => Self::Email,
            "REQ_INFO_PHONE_INVALID" => Self::Phone,
            "ADDRESS_STREET_LINE1_INVALID" => Self::Street,
            "ADDRESS_STREET_LINE2_INVALID" => Self::Street2,
            "ADDRESS_CITY_INVALID" => Self::City,
            "ADDRESS_STATE_INVALID" => Self::State,
            "ADDRESS_COUNTRY_INVALID" => Self::Country,
            "ADDRESS_POSTCODE_INVALID" | "ADDRESS_POSTAL_CODE_INVALID" => Self::Postcode,
            _ => return None,
        })
    }

    fn value(self, info: &types::OrderInfo) -> String {
        let place = info.shipping_address.clone().unwrap_or_default();
        match self {
            Self::Name => info.name.clone(),
            Self::Email => info.email_address.clone(),
            Self::Phone => info.phone_number.clone(),
            Self::Street => place.street_line1,
            Self::Street2 => place.street_line2,
            Self::City => place.city,
            Self::State => place.state,
            Self::Country => place.country_code,
            Self::Postcode => place.postal_code,
        }
    }
}

/// An invoice in money that is about to be paid, or was paid already
#[derive(Clone)]
pub struct Checkout {
    invoice: InputInvoice,
    /// The box that has asked for it, if its end matters there: a giveaway
    /// that is being made, or the letter of a gift
    pub draft: u64,
    /// That the sum is not the one that was seen there
    pub other: String,
    form: i64,
    title: String,
    about: String,
    seller: (i64, String),
    provider: String,
    photo: Option<Media>,
    /// What the price is made of, in the smallest units of the currency
    parts: Vec<(String, i64)>,
    currency: String,
    test: bool,
    notes: Vec<String>,
    /// The rules that have to be accepted first, and whether they are
    terms: String,
    agreed: bool,
    /// The tips that are offered, the largest one that can be given, and the chosen one
    tips: Vec<i64>,
    most: i64,
    tip: i64,
    /// What the seller wants to know, and what goes on to the provider
    asks: Vec<Asked>,
    passes: [bool; 2],
    info: types::OrderInfo,
    /// The number of what Telegram has checked, or nothing before that
    info_id: Option<String>,
    keep_info: bool,
    flexible: bool,
    shipping: Vec<types::ShippingOption>,
    /// The chosen one
    sent: Option<usize>,
    ways: Vec<Way>,
    way: Option<usize>,
    /// What the user sees of a new card, and what the provider gets
    card: Option<(String, String)>,
    /// Whether the card may be kept, whether that takes a password first, and
    /// whether the user wants it
    may_keep: bool,
    need_password: bool,
    keep: bool,
    step: Step,
    /// The bot is not checked by Telegram, and the user was not told yet.
    warn: bool,
    /// When it was paid and with what: this is the receipt
    paid: Option<(i64, String)>,
}

/// Digits after the point, as the Bot API has them
fn digits(currency: &str) -> u32 {
    match currency {
        "CLP" | "ISK" | "JPY" | "KRW" | "PYG" | "UGX" | "VND" | "BIF" | "DJF" | "GNF" | "KMF"
        | "RWF" | "VUV" | "XAF" | "XOF" | "XPF" | "XTR" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}
/// An amount in the smallest units of a currency.
pub fn price(amount: i64, currency: &str) -> String {
    let digits = digits(currency);
    let unit = 10u64.pow(digits);
    let (whole, rest) = (amount.unsigned_abs() / unit, amount.unsigned_abs() % unit);
    let mut text = if amount < 0 { "−".to_string() } else { String::new() };
    text += &grouped(whole.into());
    if rest > 0 {
        text += &format!(",{rest:0width$}", width = digits as usize);
    }
    let name = match currency {
        "RUB" => "₽",
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "UAH" => "₴",
        "KZT" => "₸",
        "XTR" => "⭐",
        other => other,
    };
    format!("{text}\u{a0}{name}")
}

/// What was typed as an amount, in the smallest units: `12,5` is 1250 kopecks.
fn typed_price(text: &str, currency: &str) -> Option<i64> {
    let digits = digits(currency) as usize;
    let text: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    let (whole, rest) = text.split_once([',', '.']).unwrap_or((&text, ""));
    let number = |part: &str| part.chars().all(|ch| ch.is_ascii_digit());
    if whole.is_empty() || !number(whole) || !number(rest) || rest.len() > digits {
        return None;
    }
    let unit = 10i64.pow(digits as u32);
    let rest = if digits == 0 { 0 } else { format!("{rest:0<digits$}").parse::<i64>().ok()? };
    whole.parse::<i64>().ok()?.checked_mul(unit)?.checked_add(rest)
}

/// How often a subscription is paid
fn repeats(seconds: i32) -> String {
    let days = seconds / 86400;
    match days {
        28..=31 => t("own_this_is_a_subscription").into(),
        _ => say("own_this_is_a_subscription_you", &[("days", &days)]),
    }
}

/// The chat of a giveaway, and the sum that was seen with it
fn giveaway(invoice: &InputInvoice) -> Option<(i64, i64, &str)> {
    let InputInvoice::Telegram(types::InputInvoiceTelegram { purpose }) = invoice else { return None };
    let (parameters, amount, currency) = match purpose {
        TelegramPaymentPurpose::PremiumGiveaway(one) => (&one.parameters, one.amount, &one.currency),
        TelegramPaymentPurpose::StarGiveaway(one) => (&one.parameters, one.amount, &one.currency),
        _ => return None,
    };
    Some((parameters.boosted_chat_id, amount, currency))
}

impl Checkout {
    fn new(invoice: InputInvoice, form: i64, thing: types::ProductInfo, seller: (i64, String)) -> Self {
        let photo = thing.photo.as_ref().and_then(|photo| photo_media(&photo.sizes, &photo.minithumbnail));
        Self {
            invoice,
            draft: 0,
            other: String::new(),
            form,
            title: thing.title,
            about: thing.description.text,
            seller,
            provider: String::new(),
            photo: photo.map(|(media, _)| media),
            parts: Vec::new(),
            currency: String::new(),
            test: false,
            notes: Vec::new(),
            terms: String::new(),
            agreed: false,
            tips: Vec::new(),
            most: 0,
            tip: 0,
            asks: Vec::new(),
            passes: [false; 2],
            info: Default::default(),
            info_id: None,
            keep_info: true,
            flexible: false,
            shipping: Vec::new(),
            sent: None,
            ways: Vec::new(),
            way: None,
            card: None,
            may_keep: false,
            need_password: false,
            keep: false,
            step: Step::Bill,
            warn: false,
            paid: None,
        }
    }

    /// What an invoice says, for the form and for the receipt
    fn read(&mut self, invoice: types::Invoice) {
        self.parts = invoice.price_parts.into_iter().map(|part| (part.label, part.amount)).collect();
        self.currency = invoice.currency;
        self.test = invoice.is_test;
        (self.tips, self.most) = (invoice.suggested_tip_amounts, invoice.max_tip_amount);
        self.flexible = invoice.is_flexible;
        if invoice.subscription_period > 0 {
            self.notes.push(repeats(invoice.subscription_period));
        }
        // setRecurring: the terms of a subscription have to be accepted.
        self.terms = match invoice.recurring_payment_terms_of_service_url {
            url if url.is_empty() => invoice.terms_of_service_url,
            url => url,
        };
        self.passes = [invoice.send_phone_number_to_provider, invoice.send_email_address_to_provider];
        let asks = [
            (invoice.need_name, Asked::Name),
            (invoice.need_email_address, Asked::Email),
            (invoice.need_phone_number, Asked::Phone),
        ];
        self.asks = asks.into_iter().filter(|(asked, _)| *asked).map(|(_, what)| what).collect();
        if invoice.need_shipping_address {
            self.asks.extend(ADDRESS);
        }
    }

    /// The form of an invoice in money, or why it cannot be paid
    fn of(
        invoice: InputInvoice,
        form: i64,
        thing: types::ProductInfo,
        seller: (i64, String),
        regular: types::PaymentFormTypeRegular,
    ) -> Result<Self, String> {
        let mut check = Self::new(invoice, form, thing, seller);
        check.read(regular.invoice);
        let saved = regular.saved_credentials.into_iter();
        check.ways = saved.map(|card| Way::Saved { id: card.id, title: card.title }).collect();
        match (Taker::of(&regular.payment_provider), regular.payment_provider) {
            (Some(taker), _) => check.ways.push(Way::Own(taker)),
            (None, enums::PaymentProvider::Other(page)) => {
                check.ways.push(Way::Site { title: t("own_bank_card").into(), url: page.url })
            }
            _ => {}
        }
        let more = regular.additional_payment_options.into_iter();
        check.ways.extend(more.map(|option| Way::Site { title: option.title, url: option.url }));
        check.ways.retain(|way| !matches!(way, Way::Site { url, .. } if !webview::is_safe(url)));
        if check.ways.is_empty() {
            return Err(t("own_this_payment_method_is").into());
        }
        // The first card that Telegram keeps is the usual one.
        check.way = matches!(check.ways[0], Way::Saved { .. }).then_some(0);
        (check.may_keep, check.need_password) = (regular.can_save_credentials, regular.need_password);
        check.info = regular.saved_order_info.unwrap_or_default();
        if check.total().is_none_or(|total| total <= 0) {
            return Err(t("own_the_invoice_is_not").into());
        }
        Ok(check)
    }

    pub fn invoice(&self) -> InputInvoice {
        self.invoice.clone()
    }

    fn ship(&self) -> Option<&types::ShippingOption> {
        self.shipping.get(self.sent?)
    }

    /// Everything that the card is charged with, unless that is no number
    fn total(&self) -> Option<i64> {
        let ship = self.ship().into_iter().flat_map(|option| option.price_parts.iter().map(|part| part.amount));
        let parts = self.parts.iter().map(|(_, amount)| *amount);
        parts.chain(ship).chain([self.tip]).try_fold(0i64, i64::checked_add)
    }

    fn sum(&self) -> String {
        price(self.total().unwrap_or_default(), &self.currency)
    }

    /// The bill of a giveaway. Its box has shown the sum that it asks for,
    /// and if Telegram wants another one, that is told before it is paid.
    pub fn asked_by(mut self, draft: u64) -> Self {
        self.draft = draft;
        let seen = giveaway(&self.invoice).map(|(_, amount, currency)| (amount, currency.to_string()));
        if let Some((amount, currency)) = seen.filter(|seen| Some(seen.0) != self.total() || seen.1 != self.currency) {
            self.other = say("own_giveaway_other_sum", &[("seen", &price(amount, &currency)), ("sum", &self.sum())]);
        }
        self
    }

    /// The box and the chat of the giveaway that it pays for
    pub fn giveaway(&self) -> Option<(u64, i64)> {
        giveaway(&self.invoice).map(|(chat, ..)| (self.draft, chat))
    }

    /// Who gets what is paid for, unless the user does
    fn friend(&self) -> Option<i64> {
        let InputInvoice::Telegram(types::InputInvoiceTelegram { purpose }) = &self.invoice else { return None };
        match purpose {
            TelegramPaymentPurpose::GiftedStars(gift) => Some(gift.user_id),
            TelegramPaymentPurpose::PremiumGift(gift) => Some(gift.user_id),
            _ => None,
        }
    }

    /// The field that gets the focus with the step
    pub fn first_field(&self) -> Option<Entity<TextInput>> {
        match &self.step {
            Step::Info(fields) => fields.first().map(|(_, field)| field.clone()),
            Step::Tip(field) | Step::Password(field) => Some(field.clone()),
            Step::Card(fields) => Some(fields.number.clone()),
            _ => None,
        }
    }

    /// What has to be done before it can be paid
    fn missing(&self) -> Option<Missing> {
        let asked = !self.asks.is_empty() || self.flexible;
        let known = self.card.is_some() || matches!(self.way.map(|way| &self.ways[way]), Some(Way::Saved { .. }));
        match () {
            _ if asked && self.info_id.is_none() => Some(Missing::Info),
            _ if self.flexible && self.ship().is_none() => Some(Missing::Shipping),
            _ if !known => Some(Missing::Way),
            _ if !self.terms.is_empty() && !self.agreed => Some(Missing::Terms),
            _ if self.warn => Some(Missing::Warning),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Missing {
    Info,
    Shipping,
    Way,
    Terms,
    Warning,
}

impl Rustgram {
    /// The button of an invoice, or of what is behind a price
    pub fn open_bill(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let invoice = types::InputInvoiceMessage { chat_id: chat, message_id: message };
        self.load_bill(InputInvoice::Message(invoice), None, window, cx);
    }

    /// An invoice by its name, from a link or a mini app.
    pub fn open_invoice(&mut self, name: String, app: bool, window: &mut Window, cx: &mut Context<Self>) {
        if app && (self.web_pending.is_some() || self.dialog.is_some()) {
            let answer = json!({ "slug": name, "status": "cancelled" });
            self.answer_app("invoice_closed", answer);
            return;
        }
        let slug = self.web_app.as_ref().filter(|_| app).map(|web| (web.serial, name.clone()));
        if slug.is_some() {
            // One at a time, from the first request on
            self.web_pending = Some(Pending::Invoice(name.clone(), "cancelled"));
        }
        let invoice = InputInvoice::Name(types::InputInvoiceName { name });
        self.load_bill(invoice, slug, window, cx);
    }

    /// Asks Telegram for the form of an invoice and shows it. This pays nothing.
    pub fn load_bill(
        &mut self,
        invoice: InputInvoice,
        slug: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else {
            return match self.demo_bill(invoice, cx) {
                Page::Deal(deal) => _ = self.star_open(Page::Deal(deal), window, cx),
                page => self.show_bill(page, slug, window, cx),
            };
        };
        cx.spawn_in(window, async move |this, cx| {
            // What a message sells is told by the message itself.
            let mut content = None;
            if let InputInvoice::Message(place) = &invoice
                && let Ok(enums::Message::Message(found)) =
                    functions::get_message(place.chat_id, place.message_id, client).await
            {
                if let MessageContent::MessageInvoice(sold) = &found.content
                    && sold.receipt_message_id != 0
                {
                    let (chat, receipt) = (place.chat_id, sold.receipt_message_id);
                    let _ = this.update_in(cx, |this, window, cx| this.open_receipt(chat, receipt, window, cx));
                    return;
                }
                content = Some(found.content);
            }
            let form = functions::get_payment_form(invoice.clone(), Some(theme()), client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let made = match form {
                    Ok(enums::PaymentForm::PaymentForm(form)) => this.bill_page(form, invoice, content, cx),
                    Err(error) => Err(match error.message.as_str() {
                        "INVOICE_ALREADY_PAID" => t("lng_payments_already_paid").into(),
                        message => say("own_the_invoice_did_not", &[("message", &message)]),
                    }),
                };
                match made {
                    Ok(page) => this.show_bill(page, slug, window, cx),
                    Err(text) => {
                        if slug.is_some() {
                            this.web_pending = None;
                        }
                        this.notify_user(text, cx);
                        this.tell_app(&slug, "failed");
                    }
                }
            });
        })
        .detach();
    }

    /// Makes a box of the form that Telegram has given.
    pub fn bill_page(
        &mut self,
        form: types::PaymentForm,
        invoice: InputInvoice,
        content: Option<MessageContent>,
        cx: &mut Context<Self>,
    ) -> Result<Page, String> {
        let seller = (form.seller_bot_user_id, self.chat_name(form.seller_bot_user_id));
        if let Some(photo) = &form.product_info.photo
            && let Some((_, file)) = photo_media(&photo.sizes, &photo.minithumbnail)
        {
            self.fetch(file, cx);
        }
        let title = form.product_info.title.clone();
        let spend = |to: (i64, String), title: &str, words: String, price: i64, then: Then| {
            if price <= 0 {
                return Err(t("own_the_invoice_is_not").to_string());
            }
            let what = What::Form { invoice: invoice.clone(), form: form.id, then };
            Ok(Page::Spend(Spend { to, title: title.into(), words, price, action: None, what }))
        };
        match form.r#type {
            PaymentFormType::Stars(stars) => {
                let count = stars.star_count;
                if let (Some(MessageContent::MessagePaidMedia(sold)), InputInvoice::Message(place)) = (&content, &invoice) {
                    let name = self.chat_name(place.chat_id);
                    let media = media_words(&sold.media);
                    let values = [("media", media.as_str()), ("chat", name.as_str())];
                    let words = tn("lng_credits_box_out_media", count, &values);
                    let title = t("lng_credits_box_out_title");
                    return spend((place.chat_id, name.clone()), title, words, count, Then::Media);
                }
                let values = [("text", title.as_str()), ("bot", seller.1.as_str())];
                let words = tn("lng_credits_box_out_sure", count, &values);
                spend(seller, t("lng_credits_box_out_title"), words, count, Then::Paid)
            }
            PaymentFormType::StarSubscription(stars) => {
                let (count, period) = (stars.pricing.star_count, stars.pricing.period);
                let joins = matches!(
                    &invoice,
                    InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::JoinChat(_) })
                );
                if joins && count > 0 {
                    return Ok(join_page(invoice.clone(), form.id, &title, count, period));
                }
                let values = [("title", title.as_str()), ("recipient", seller.1.as_str())];
                let words = tn("lng_credits_box_out_subscription_bot", count, &values);
                let words = format!("{words}\n{}", repeats(period));
                let mut page = spend(seller, &title, words, count, Then::Paid)?;
                if let Page::Spend(spend) = &mut page {
                    spend.action = Some(tn("lng_credits_box_out_subscription_confirm", count, &[("emoji", STAR)]));
                }
                Ok(page)
            }
            PaymentFormType::Regular(regular) => {
                let (bot, provider) = (seller.0, regular.payment_provider_user_id);
                let own = matches!(invoice, InputInvoice::Telegram(_));
                let mut check = Checkout::of(invoice, form.id, form.product_info, seller, regular)?;
                check.provider = self.chat_name(provider);
                // isBotTrustedPayment: what Telegram itself sells and those it has checked need no warning.
                let known = self.badges.get(&bot).is_some_and(|badge| badge.verified);
                check.warn = !own && !known && !self.stars.trusted.contains(&bot);
                Ok(Page::Invoice(Box::new(check)))
            }
        }
    }

    fn show_bill(&mut self, page: Page, slug: Option<(u64, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let waits = slug.as_ref().is_none_or(|(serial, _)| self.app_is(*serial));
        // Nothing is paid behind the passcode, and the app may be gone.
        if crate::app::lock::on() || !waits {
            self.web_pending = None;
            return self.tell_app(&slug, "cancelled");
        }
        if let Some((_, name)) = &slug {
            self.come_forward(window, cx);
            self.web_pending = Some(Pending::Invoice(name.clone(), "cancelled"));
        }
        self.star_open_for(page, slug, window, cx);
    }

    pub fn tell_app(&self, slug: &Option<(u64, String)>, status: &str) {
        if let Some((serial, slug)) = slug {
            self.answer_late(*serial, "invoice_closed", json!({ "slug": slug, "status": status }));
        }
    }

    /// What the app hears when this box is closed: `CheckoutProcess::panelCloseSure`
    pub fn app_payment(&mut self, serial: u64, now: &'static str) {
        let asked = self.star_bill(serial).is_some_and(|bill| bill.slug.is_some());
        if let Some(Pending::Invoice(_, status)) = self.web_pending.as_mut().filter(|_| asked) {
            *status = now;
        }
    }

    /// What was paid once: the receipt of a message that says so
    pub fn open_receipt(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_payment_receipt(chat, message, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let receipt = match found {
                    Ok(enums::PaymentReceipt::PaymentReceipt(receipt)) => receipt,
                    Err(error) => {
                        return this.notify_user(say("own_the_invoice_did_not", &[("message", &error.message)]), cx);
                    }
                };
                let seller = (receipt.seller_bot_user_id, this.chat_name(receipt.seller_bot_user_id));
                if let Some(photo) = &receipt.product_info.photo
                    && let Some((_, file)) = photo_media(&photo.sizes, &photo.minithumbnail)
                {
                    this.fetch(file, cx);
                }
                let page = match receipt.r#type {
                    PaymentReceiptType::Regular(paid) => {
                        let nothing = InputInvoice::Name(Default::default());
                        let mut check = Checkout::new(nothing, 0, receipt.product_info, seller);
                        check.read(paid.invoice);
                        check.provider = this.chat_name(paid.payment_provider_user_id);
                        check.info = paid.order_info.unwrap_or_default();
                        check.shipping = paid.shipping_option.into_iter().collect();
                        check.sent = (!check.shipping.is_empty()).then_some(0);
                        (check.tip, check.terms) = (paid.tip_amount, String::new());
                        check.paid = Some((receipt.date.into(), paid.credentials_title));
                        Page::Invoice(Box::new(check))
                    }
                    PaymentReceiptType::Stars(paid) => Page::Deal(Box::new(crate::stars::ledger::Deal::receipt(
                        paid.transaction_id,
                        paid.star_count,
                        receipt.date.into(),
                        seller,
                        receipt.product_info.title,
                    ))),
                };
                this.star_open(page, window, cx);
            });
        })
        .detach();
    }

    /// The open form of a box
    fn checkout(&mut self, serial: u64) -> Option<&mut Checkout> {
        match &mut self.star_bill(serial)?.page {
            Page::Invoice(check) => Some(check),
            _ => None,
        }
    }

    /// The same for what the user changes in it. What is on its way to
    /// Telegram does not change any more.
    fn checkout_idle(&mut self, serial: u64) -> Option<&mut Checkout> {
        self.star_bill(serial).filter(|bill| bill.busy.is_none())?;
        self.checkout(serial)
    }

    /// EditCard::sensitiveTextPresent: whether the numbers of a real card are
    /// in the form. No screenshot has them then.
    pub fn pay_hides(&self, cx: &gpui::App) -> bool {
        let Some(Dialog::Pay(bill)) = &self.dialog else { return false };
        let Page::Invoice(check) = &bill.page else { return false };
        let Step::Card(CardFields { number, date, cvc, .. }) = &check.step else { return false };
        !check.test && [number, date, cvc].into_iter().any(|field| !field.read(cx).text().is_empty())
    }

    /// Shows another part of the form.
    fn checkout_step(&mut self, serial: u64, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bill) = self.star_bill(serial).filter(|bill| bill.busy.is_none()) else { return };
        (bill.told, bill.since) = (None, std::time::Instant::now());
        if let Page::Invoice(check) = &mut bill.page {
            check.step = step;
        }
        if let Some(focus) = bill.focus(cx) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Esc in a part of the form leaves only that part: Panel::showBox.
    pub fn checkout_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Pay(bill)) = &self.dialog else { return false };
        let (serial, idle) = (bill.serial, bill.busy.is_none());
        let part = matches!(&bill.page, Page::Invoice(check) if idle && !matches!(check.step, Step::Bill));
        if part {
            self.checkout_step(serial, Step::Bill, window, cx);
        }
        part
    }

    fn checkout_field(
        &mut self,
        serial: u64,
        words: &'static str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        let input = cx.new(|cx| TextInput::new(words, cx));
        input.update(cx, |input, cx| input.set(text, cx));
        // Enter goes on to the next step, but it never pays.
        cx.subscribe_in(&input, window, move |this, _, event, window, cx| {
            let pays = this.checkout(serial).is_none_or(|check| matches!(check.step, Step::Password(_) | Step::Bill));
            if matches!(event, InputEvent::Submitted) && !pays {
                this.star_press(serial, window, cx);
            }
        })
        .detach();
        input
    }

    fn ask_info(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((asks, info)) = self.checkout(serial).map(|check| (check.asks.clone(), check.info.clone())) else { return };
        self.star_learn_countries(cx);
        let fields = asks
            .into_iter()
            .map(|asked| {
                let mut text = asked.value(&info);
                if asked == Asked::Country {
                    text = self.stars.country_name(&text);
                }
                (asked, self.checkout_field(serial, asked.words(), &text, window, cx))
            })
            .collect();
        self.checkout_step(serial, Step::Info(fields), window, cx);
    }

    fn ask_card(&mut self, serial: u64, taker: &Taker, window: &mut Window, cx: &mut Context<Self>) {
        self.star_learn_countries(cx);
        let mut make = |words| self.checkout_field(serial, words, "", window, cx);
        let wants = taker.wants();
        let more = [(Asked::Country, "lng_payments_billing_country"), (Asked::Postcode, "lng_payments_billing_zip_code"), (Asked::Name, "lng_payments_card_holder")];
        let more = more.into_iter().zip(wants).filter(|(_, wanted)| *wanted);
        let more = more.map(|((asked, words), _)| (asked, make(t(words)))).collect();
        let (number, date) = (make(t("lng_payments_card_number")), make(t("lng_payments_card_expire_date")));
        let cvc = make(t("lng_payments_card_cvc"));
        cvc.update(cx, |cvc, cx| {
            *cvc = TextInput::new(t("lng_payments_card_cvc"), cx).masked();
        });
        for (input, date) in [(&number, false), (&date, true)] {
            cx.subscribe(input, move |_, input, event, cx| {
                if !matches!(event, InputEvent::Changed) {
                    return;
                }
                let Some(cursor) = input.read(cx).cursor_alone() else { return };
                let (made, at) = card::written(input.read(cx).text(), cursor, date);
                if made != input.read(cx).text() {
                    input.update(cx, |input, cx| input.rewritten(&made, at, cx));
                }
            })
            .detach();
        }
        self.checkout_step(serial, Step::Card(CardFields { number, date, cvc, more }), window, cx);
    }

    /// One of the ways to pay was chosen.
    fn choose_way(&mut self, serial: u64, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(check) = self.checkout_idle(serial) else { return };
        let Some(way) = check.ways.get(at).cloned() else { return };
        (check.way, check.card) = (Some(at), None);
        match way {
            Way::Saved { .. } => self.checkout_step(serial, Step::Bill, window, cx),
            Way::Own(taker) => self.ask_card(serial, &taker, window, cx),
            Way::Site { url, .. } => {
                self.checkout_step(serial, Step::Bill, window, cx);
                self.show_page(Kind::Card, t("own_payment").into(), webview::Page::Url(url), None, 0, window, cx);
                self.bill = Some((serial, self.bots.serial));
            }
        }
    }

    /// The main button of the form: the next thing that is missing, and with
    /// nothing missing the payment.
    pub fn pay_next(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(check) = self.checkout(serial).map(|check| check.clone()) else { return };
        match check.step.clone() {
            _ if check.paid.is_some() => self.star_close(serial, window, cx),
            Step::Info(fields) => self.check_info(serial, check, fields, window, cx),
            Step::Card(fields) => self.check_card(serial, check, fields, window, cx),
            Step::Password(field) => self.check_password(serial, check, field, window, cx),
            Step::Shipping | Step::Ways => self.checkout_step(serial, Step::Bill, window, cx),
            Step::Tip(field) => {
                let typed = field.read(cx).text().trim().to_string();
                let tip = if typed.is_empty() { Some(0) } else { typed_price(&typed, &check.currency) };
                match tip {
                    Some(tip) if tip > check.most => {
                        let most = price(check.most, &check.currency);
                        self.star_tell(serial, tf("lng_payments_tips_max", &[("amount", &most)]), cx)
                    }
                    Some(tip) => {
                        if let Some(check) = self.checkout(serial) {
                            check.tip = tip;
                        }
                        self.checkout_step(serial, Step::Bill, window, cx);
                    }
                    None => self.star_tell(serial, t("own_star_bad_amount").into(), cx),
                }
            }
            Step::Warning => {
                self.stars.trusted.insert(check.seller.0);
                if let Some(check) = self.checkout(serial) {
                    check.warn = false;
                }
                // The sum is seen again before it is paid.
                self.checkout_step(serial, Step::Bill, window, cx);
            }
            Step::Bill => match check.missing() {
                Some(Missing::Info) => self.ask_info(serial, window, cx),
                Some(Missing::Shipping) => self.checkout_step(serial, Step::Shipping, window, cx),
                Some(Missing::Way) if check.ways.len() == 1 => self.choose_way(serial, 0, window, cx),
                Some(Missing::Way) => self.checkout_step(serial, Step::Ways, window, cx),
                Some(Missing::Terms) => {
                    let text = tf("lng_payments_terms_text_once", &[("bot", &check.seller.1)]);
                    self.star_tell(serial, text, cx);
                }
                Some(Missing::Warning) => self.checkout_step(serial, Step::Warning, window, cx),
                None => self.send_payment(serial, check, window, cx),
            },
        }
    }

    /// Telegram and the bot look at the name, the contacts and the address.
    fn check_info(
        &mut self,
        serial: u64,
        check: Checkout,
        fields: Vec<(Asked, Entity<TextInput>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = |asked: Asked| {
            let field = fields.iter().find(|(other, _)| *other == asked);
            field.map(|(_, field)| field.read(cx).text().trim().to_string()).unwrap_or_default()
        };
        let mut info = types::OrderInfo {
            name: text(Asked::Name),
            phone_number: text(Asked::Phone),
            email_address: text(Asked::Email),
            shipping_address: None,
        };
        if check.asks.contains(&Asked::Street) {
            let typed = text(Asked::Country);
            let Some(country) = self.stars.country_code(&typed) else {
                return self.star_tell(serial, wrong_words(Asked::Country), cx);
            };
            info.shipping_address = Some(types::Address {
                country_code: country,
                state: text(Asked::State),
                city: text(Asked::City),
                street_line1: text(Asked::Street),
                street_line2: text(Asked::Street2),
                postal_code: text(Asked::Postcode),
            });
        }
        let may_miss = [Asked::Street2, Asked::State];
        if let Some(empty) = check.asks.iter().find(|asked| !may_miss.contains(asked) && text(**asked).is_empty()) {
            return self.star_tell(serial, wrong_words(*empty), cx);
        }
        let taken = move |this: &mut Self, valid: types::ValidatedOrderInfo, info, window: &mut Window, cx: &mut Context<Self>| {
            let Some(check) = this.checkout(serial) else { return };
            (check.info, check.info_id) = (info, Some(valid.order_info_id));
            // fillInvoiceFromMessage: the only way to send it needs no choice.
            check.sent = (valid.shipping_options.len() == 1).then_some(0);
            check.shipping = valid.shipping_options;
            let next = if check.flexible && check.sent.is_none() { Step::Shipping } else { Step::Bill };
            this.checkout_step(serial, next, window, cx);
        };
        let Some(client) = self.client() else {
            let part = |label: &str, amount| types::LabeledPricePart { label: label.into(), amount };
            let option = |id: &str, title: &str, amount| types::ShippingOption {
                id: id.into(),
                title: title.into(),
                price_parts: vec![part(title, amount)],
            };
            let options = vec![option("1", "Почта", 35000), option("2", "Курьер", 79000)];
            let valid = types::ValidatedOrderInfo {
                order_info_id: "demo".into(),
                shipping_options: if check.flexible { options } else { Vec::new() },
            };
            return taken(self, valid, info, window, cx);
        };
        let request = functions::validate_order_info(check.invoice, Some(info.clone()), check.keep_info, client);
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(enums::ValidatedOrderInfo::ValidatedOrderInfo(valid)) => taken(this, valid, info, window, cx),
            Err(error) => {
                let text = match (Asked::wrong(&error.message), error.message.as_str()) {
                    (Some(asked), _) => wrong_words(asked),
                    (_, "SHIPPING_NOT_AVAILABLE") => t("lng_payments_shipping_not_available").into(),
                    (_, message) => say("own_it_did_not_work", &[("message", &message)]),
                };
                this.star_tell(serial, text, cx);
            }
        });
    }

    /// The provider gets the numbers of the card and gives a token for them.
    fn check_card(
        &mut self,
        serial: u64,
        check: Checkout,
        fields: CardFields,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Way::Own(taker)) = check.way.map(|way| check.ways[way].clone()) else { return };
        let text = |field: &Entity<TextInput>| field.read(cx).text().trim().to_string();
        let more = |asked: Asked| {
            let field = fields.more.iter().find(|(other, _)| *other == asked);
            field.map(|(_, field)| text(field))
        };
        let (number, cvc) = (card::digits(&text(&fields.number)), text(&fields.cvc));
        let (_, month, _) = model::civil(model::day(model::now()));
        let year = model::civil(model::day(model::now())).0 as u32;
        let date = card::expiry(&text(&fields.date), (month, year));
        let country = more(Asked::Country).map(|typed| self.stars.country_code(&typed));
        let empty = |asked| more(asked).is_some_and(|text| text.is_empty());
        let wrong = match () {
            _ if !card::is_number(&number) => Some(t("own_star_card_number")),
            _ if date.is_none() => Some(t("own_star_card_date")),
            _ if !card::cvc_fits(&number, &cvc) => Some(t("own_star_card_cvc")),
            _ if country == Some(None) => Some(t("own_star_card_country")),
            _ if empty(Asked::Postcode) => Some(t("own_star_card_zip")),
            _ if empty(Asked::Name) => Some(t("own_star_card_name")),
            _ => None,
        };
        let (None, Some((month, year))) = (wrong, date) else {
            return self.star_tell(serial, wrong.unwrap_or_default().into(), cx);
        };
        let typed = card::Card {
            number,
            month,
            year,
            cvc,
            name: more(Asked::Name).unwrap_or_default(),
            country: country.flatten().unwrap_or_default(),
            zip: more(Asked::Postcode).unwrap_or_default(),
        };
        let demo = self.client().is_none();
        let (sender, answer) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let made = match demo {
                true => Ok((format!("Card *{}", &typed.number[typed.number.len() - 4..]), "{}".into())),
                false => card::token(&taker, typed, check.test),
            };
            let _ = sender.send(made);
        });
        self.star_wait(serial, answer, window, cx, move |this, answer, window, cx| {
            match answer.unwrap_or(Err(Wrong::Failed)) {
                Ok(card) => {
                    // The fields go away with the step, and the numbers with them.
                    if let Some(check) = this.checkout(serial) {
                        check.card = Some(card);
                    }
                    this.checkout_step(serial, Step::Bill, window, cx);
                }
                Err(wrong) => {
                    let text = t(match wrong {
                        Wrong::Number => "own_star_card_number",
                        Wrong::Date => "own_star_card_date",
                        Wrong::Cvc => "own_star_card_cvc",
                        Wrong::Declined => "lng_payments_card_declined",
                        Wrong::Failed => "own_star_card_failed",
                    });
                    this.star_tell(serial, text.into(), cx);
                }
            }
        });
    }

    /// The password lets a kept card be used, and the press that sent it pays:
    /// the button has said how much.
    fn check_password(
        &mut self,
        serial: u64,
        check: Checkout,
        field: Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = field.update(cx, |field, cx| field.take(cx));
        let Some(client) = self.client() else { return self.payment_done(serial, &check, window, cx) };
        if password.is_empty() {
            return self.star_tell(serial, sheet::password_words("PASSWORD_EMPTY"), cx);
        }
        let Some(paying) = sheet::Paying::begin(client, &check.invoice) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let request = functions::create_temporary_password(password, PASSWORD, client);
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => this.send_credentials(serial, check, paying, window, cx),
            Err(error) => this.star_tell(serial, sheet::password_words(&error.message), cx),
        });
    }

    /// Everything is known. A kept card may still need the password.
    fn send_payment(&mut self, serial: u64, check: Checkout, window: &mut Window, cx: &mut Context<Self>) {
        let kept = check.card.is_none();
        let Some(client) = self.client() else {
            if kept && check.need_password {
                return self.ask_pay_password(serial, window, cx);
            }
            return self.payment_done(serial, &check, window, cx);
        };
        // Held from the press on. The same may be paid for in another window
        // while the password is asked about, and this would pay once more.
        let Some(paying) = sheet::Paying::begin(client, &check.invoice) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        if !kept {
            return self.send_credentials(serial, check, paying, window, cx);
        }
        let request = functions::get_temporary_password_state(client);
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            // A minute more, so that it does not end on the way
            Ok(enums::TemporaryPasswordState::TemporaryPasswordState(state))
                if state.has_password && state.valid_for > 60 =>
            {
                this.send_credentials(serial, check, paying, window, cx)
            }
            _ => this.ask_pay_password(serial, window, cx),
        });
    }

    fn ask_pay_password(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| TextInput::new(t("lng_signin_password"), cx).masked());
        self.checkout_step(serial, Step::Password(field), window, cx);
    }

    /// The payment itself, after the press of a button with the sum on it
    fn send_credentials(
        &mut self,
        serial: u64,
        check: Checkout,
        paying: sheet::Paying,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        // The box may have been closed while the password was checked.
        if self.checkout(serial).is_none() {
            return self.notify_user(t("own_star_not_paid").into(), cx);
        }
        let credentials = match (&check.card, check.way.map(|way| &check.ways[way])) {
            (Some((_, data)), _) => InputCredentials::New(types::InputCredentialsNew {
                data: data.clone(),
                allow_save: check.keep && check.may_keep && !check.need_password,
            }),
            (None, Some(Way::Saved { id, .. })) => {
                InputCredentials::Saved(types::InputCredentialsSaved { saved_credentials_id: id.clone() })
            }
            _ => return,
        };
        let ship = check.ship().map(|option| option.id.clone()).unwrap_or_default();
        self.giveaway_sent(&check, cx);
        let (invoice, form, tip) = (check.invoice.clone(), check.form, check.tip);
        let info = check.info_id.clone().unwrap_or_default();
        let request = async move {
            let _paying = paying;
            // PLACE OF PAYMENT: money from a card
            functions::send_payment_form(invoice, form, info, ship, Some(credentials), tip, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(PaymentResult::PaymentResult(paid)) if paid.success => this.payment_done(serial, &check, window, cx),
            Ok(PaymentResult::PaymentResult(paid)) => {
                let slug = this.star_bill(serial).and_then(|bill| bill.slug.take());
                this.tell_app(&slug, "pending");
                if slug.is_some() {
                    this.web_pending = None;
                }
                this.star_close(serial, window, cx);
                this.giveaway_answered(&check, Ended::Pending, window, cx);
                this.premium_given(&check, window, cx);
                this.notify_user(t("own_the_bank_asks_you").into(), cx);
                this.star_verify(paid.verification_url, cx);
            }
            // Its form could be paid once more, so the bill goes, and the box
            // under it tells what is known.
            Err(error) if check.giveaway().is_some() && sheet::verdict(&error, false) == Verdict::Unknown => {
                this.star_close(serial, window, cx);
                this.giveaway_answered(&check, Ended::Lost, window, cx);
            }
            Err(error) => {
                this.giveaway_answered(&check, Ended::Refused, window, cx);
                this.star_wrong(serial, &error, window, cx);
            }
        });
    }

    /// Premium for somebody is paid for, or the bank has it: the letter that
    /// has asked for the bill goes, with what it was chosen in. Nothing else
    /// that is open has to do with it.
    fn premium_given(&mut self, check: &Checkout, window: &mut Window, cx: &mut Context<Self>) {
        if let InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(_) }) = check.invoice {
            let gifts = self.gift_chain(check.draft);
            self.gift_close(&gifts, false, window, cx);
        }
    }

    fn payment_done(&mut self, serial: u64, check: &Checkout, window: &mut Window, cx: &mut Context<Self>) {
        let slug = self.star_bill(serial).and_then(|bill| bill.slug.take());
        self.tell_app(&slug, "paid");
        if slug.is_some() {
            self.web_pending = None;
        }
        self.star_close(serial, window, cx);
        if self.client().is_none() {
            self.star_demo_bought(&check.invoice, window, cx);
        }
        let values = [("amount", check.sum()), ("title", check.title.clone())];
        let values = values.each_ref().map(|(name, value)| (*name, value.as_str()));
        self.notify_user(tf("lng_payments_success", &values).replace("**", ""), cx);
        match &check.invoice {
            InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(_) }) => {
                self.premium_given(check, window, cx)
            }
            InputInvoice::Telegram(_) => self.star_packed(check.draft, window, cx),
            _ => {}
        }
        self.giveaway_answered(check, Ended::Paid, window, cx);
    }

    /// The provider's page has taken a card. Nothing is paid yet.
    pub fn on_card(&mut self, title: String, data: String, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.slot(Kind::Card).as_ref().map(|web| web.serial);
        self.close_web(Kind::Card, cx);
        // The page of another bill may be open still while that of this one comes.
        let Some((serial, _)) = self.bill.filter(|(_, from)| page == Some(*from)) else { return };
        self.bill = None;
        let title = if title.is_empty() { t("own_the_card_is_added").into() } else { title };
        // Whoever has closed the box meanwhile does not want to pay.
        let Some(check) = self.checkout(serial) else { return };
        check.card = Some((title, data));
        if let Some(bill) = self.star_bill(serial) {
            bill.since = std::time::Instant::now();
        }
        if !crate::app::hidden::on() {
            window.activate_window();
        }
        cx.notify();
    }

    // What the form looks like

    pub fn checkout_box(&self, bill: &Bill, check: &Checkout, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let (name, body, action) = match &check.step {
            Step::Bill => {
                let test = check.test;
                let name = match (check.paid.is_some(), test) {
                    (true, false) => "lng_payments_receipt_title",
                    (true, true) => "lng_payments_receipt_label_test",
                    (false, false) => "lng_payments_checkout_title",
                    (false, true) => "lng_payments_invoice_label_test",
                };
                let action = match check.paid {
                    Some(_) => String::new(),
                    None => tf("lng_payments_pay_amount", &[("amount", &check.sum())]),
                };
                (name, self.checkout_bill(serial, check, cx), action)
            }
            Step::Info(fields) => {
                let mut body = self.checkout_fields(serial, fields, cx);
                let passes = match check.passes {
                    [true, true] => "lng_payments_to_provider_phone_email",
                    [true, false] => "lng_payments_to_provider_phone",
                    [false, true] => "lng_payments_to_provider_email",
                    _ => "",
                };
                if !passes.is_empty() {
                    body = body.child(muted(tf(passes, &[("provider", &check.provider)])));
                }
                let keep = checkbox("pay-keep-info", t("lng_payments_save_information").into(), check.keep_info, pixels());
                let body = body.child(keep.on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(check) = this.checkout_idle(serial) {
                        check.keep_info = !check.keep_info;
                    }
                    cx.notify();
                })));
                ("lng_payments_shipping_address_title", body, t("lng_settings_save").into())
            }
            Step::Shipping => {
                let rows = check.shipping.iter().enumerate().map(|(at, option)| {
                    let sum = option.price_parts.iter().try_fold(0i64, |sum, part| sum.checked_add(part.amount));
                    let sum = price(sum.unwrap_or_default(), &check.currency);
                    choice(("pay-ship", at), &option.title, Some(sum), check.sent == Some(at)).on_click(cx.listener(
                        move |this, _, window, cx| {
                            if let Some(check) = this.checkout_idle(serial) {
                                check.sent = Some(at);
                            }
                            this.checkout_step(serial, Step::Bill, window, cx);
                        },
                    ))
                });
                ("lng_payments_shipping_method", div().children(rows), String::new())
            }
            Step::Ways => {
                let rows = check.ways.iter().enumerate().map(|(at, way)| {
                    choice(("pay-way", at), way.title(), None, check.way == Some(at))
                        .on_click(cx.listener(move |this, _, window, cx| this.choose_way(serial, at, window, cx)))
                });
                ("lng_payments_payment_method", div().children(rows), String::new())
            }
            Step::Tip(typed) => {
                ("lng_payments_tips_box_title", div().child(field(typed)), t("lng_settings_save").into())
            }
            Step::Card(fields) => {
                let half = |input| div().flex_1().min_w_0().child(field(input));
                let mut body = div().child(field(&fields.number)).child(
                    div().mt(px(8.)).flex().gap(px(16.)).child(half(&fields.date)).child(half(&fields.cvc)),
                );
                if !fields.more.is_empty() {
                    body = body.child(self.checkout_fields(serial, &fields.more, cx).mt(px(8.)));
                }
                if check.need_password {
                    body = body.child(muted(t("lng_payments_need_password").into()));
                } else if check.may_keep {
                    let keep = checkbox("pay-keep", t("lng_payments_save_information").into(), check.keep, pixels());
                    body = body.child(keep.on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(check) = this.checkout_idle(serial) {
                            check.keep = !check.keep;
                        }
                        cx.notify();
                    })));
                }
                let by = tf("lng_payments_processed_by", &[("provider", &check.provider)]);
                ("lng_payments_card_title", body.child(muted(by)), t("lng_continue").into())
            }
            Step::Password(typed) => {
                let card = check.way.map(|way| check.ways[way].title().to_string()).unwrap_or_default();
                let words = tf("lng_payments_password_description", &[("card", &card)]);
                let body = div().child(words).child(div().mt(px(8.)).child(field(typed)));
                let action = tf("lng_payments_pay_amount", &[("amount", &check.sum())]);
                ("lng_payments_password_title", body, action)
            }
            Step::Warning => {
                let bot = check.seller.1.as_str();
                let values =
                    [("bot1", bot), ("bot2", bot), ("bot3", bot), ("provider", check.provider.as_str())];
                let words = tf("lng_payments_warning_body", &values);
                ("lng_payments_warning_title", div().child(emoji::rich(&words)), t("lng_continue").into())
            }
        };
        let body = div().id(name).max_h(px(crate::ui::list_room(230., 400.))).overflow_y_scroll().px(px(24.)).child(body);
        let back = !matches!(check.step, Step::Bill);
        self.star_plain(bill, t(name), cx)
            .child(scroll::scrolled((name, 1usize), body, |bar| bar.solid()))
            .map(|el| match action.is_empty() {
                true => el.children(self.star_told(bill)),
                false => el.child(self.star_button(bill, action, cx)),
            })
            .when(back, |el| {
                let back = crate::kit::boxes::button("pay-back", t("lng_go_back"), "lightButtonFg");
                el.child(crate::kit::boxes::buttons().child(back.on_click(cx.listener(
                    move |this, _, window, cx| this.checkout_step(serial, Step::Bill, window, cx),
                ))))
            })
    }

    /// Fields in a column. Under that of the country are those it may mean.
    fn checkout_fields(&self, serial: u64, fields: &[(Asked, Entity<TextInput>)], cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap(px(8.)).children(fields.iter().map(|(asked, input)| {
            let meant = match asked {
                Asked::Country => self.stars.countries_like(input.read(cx).text()),
                _ => Vec::new(),
            };
            let meant = meant.into_iter().enumerate().map(|(i, name)| {
                let input = input.clone();
                choice(("pay-country", i), &name.clone(), None, false).on_click(cx.listener(move |this, _, _, cx| {
                    let _ = this.checkout(serial);
                    input.update(cx, |input, cx| input.set(&name, cx));
                }))
            });
            div().child(field(input)).children(meant)
        }))
    }

    /// FormSummary: what is sold, the sum, and rows that lead to the rest
    fn checkout_bill(&self, serial: u64, check: &Checkout, cx: &mut Context<Self>) -> Div {
        let paid = check.paid.is_some();
        // paymentsThumbnailSize
        let photo = check.photo.as_ref().map(|media| {
            let picture = self.files.get(&media.file).map(|path| gpui::img(path.clone()));
            let picture = picture.or_else(|| media.preview.clone().map(gpui::img));
            div().flex_none().size(px(80.)).rounded(px(6.)).overflow_hidden().children(
                picture.map(|picture| picture.size_full().object_fit(gpui::ObjectFit::Cover)),
            )
        });
        let words = div()
            .min_w_0()
            .flex_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).child(emoji::text(&check.title)))
            .when(!check.about.is_empty(), |el| {
                let about = div().id("pay-about").max_h(px(90.)).overflow_y_scroll().child(emoji::text(&check.about));
                el.child(div().mt(px(3.)).child(about))
            })
            .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(emoji::text(&check.seller.1)));
        let line = |name: &str, sum: i64, color: &str| {
            div()
                .mt(px(6.))
                .flex()
                .justify_between()
                .gap(px(12.))
                .text_color(c(color))
                .child(div().min_w_0().truncate().child(emoji::text(name)))
                .child(div().flex_none().child(price(sum, &check.currency)))
        };
        let ship = check.ship().into_iter().flat_map(|option| &option.price_parts);
        let mut body = div().child(div().flex().gap(px(14.)).children(photo).child(words)).child(div().h(px(8.)));
        if !check.other.is_empty() {
            body = body.child(div().py(px(4.)).text_color(c("attentionButtonFg")).child(check.other.clone()));
        }
        if let Some(friend) = check.friend() {
            let name = self.chat_name(friend);
            body = body.child(row("pay-friend", None, t("lng_credits_box_history_entry_peer"), name).cursor_default());
        }
        if let Some((date, _)) = &check.paid {
            let date = model::exact(*date);
            body = body.child(row("pay-date", None, t("lng_payments_date_label"), date).cursor_default());
        }
        body = body
            .children(check.parts.iter().map(|(name, sum)| line(name, *sum, "windowSubTextFg")))
            .children(ship.map(|part| line(&part.label, part.amount, "windowSubTextFg")));
        if check.tip > 0 || check.most > 0 && !paid {
            let tips = check.tips.iter().enumerate().map(|(i, tip)| {
                let (tip, on) = (*tip, *tip == check.tip);
                let (bg, fg) = if on { ("activeButtonBg", "activeButtonFg") } else { ("lightButtonBgOver", "lightButtonFg") };
                let pill = div().id(("pay-tip", i)).px(px(10.)).h(px(28.)).rounded(px(14.)).flex().items_center();
                key_stop(pill.cursor_pointer().bg(c(bg)).text_color(c(fg)), "lightButtonBgRipple")
                    .child(price(tip, &check.currency))
                    // A second press takes the tip back.
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(check) = this.checkout_idle(serial) {
                            check.tip = if check.tip == tip { 0 } else { tip };
                        }
                        cx.notify();
                    }))
            });
            let own = line(t("lng_payments_tips_label"), check.tip, "windowActiveTextFg").id("pay-tip-own");
            let own = own.when(!paid, |el| {
                el.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                    let Some(check) = this.checkout(serial) else { return };
                    let text = if check.tip > 0 { plain(check.tip, &check.currency) } else { String::new() };
                    let field = this.checkout_field(serial, t("lng_payments_tips_label"), &text, window, cx);
                    this.checkout_step(serial, Step::Tip(field), window, cx);
                }))
            });
            body = body.child(own);
            if !paid {
                body = body.child(div().mt(px(8.)).flex().flex_wrap().gap(px(6.)).children(tips));
            }
        }
        let total = line(t("lng_payments_total_label"), check.total().unwrap_or_default(), "windowBoldFg");
        body = body.child(total.mt(px(10.)).font_weight(FontWeight::SEMIBOLD)).child(div().h(px(8.)));
        let way = match (&check.paid, &check.card, check.way) {
            (Some((_, title)), ..) => title.clone(),
            (_, Some((title, _)), _) => title.clone(),
            (.., Some(way)) if matches!(check.ways[way], Way::Saved { .. }) => check.ways[way].title().into(),
            _ => String::new(),
        };
        let goes = |el: Stateful<Div>, step: fn(&mut Self, u64, &mut Window, &mut Context<Self>), cx: &mut Context<Self>| {
            if paid {
                return el.cursor_default();
            }
            el.on_click(cx.listener(move |this, _, window, cx| step(this, serial, window, cx)))
        };
        body = body.child(goes(
            row("pay-method", Some("payments_payment_card"), t("lng_payments_payment_method"), way),
            |this, serial, window, cx| this.checkout_step(serial, Step::Ways, window, cx),
            cx,
        ));
        let place = check.info.shipping_address.as_ref().map(|place| {
            let lines = [&place.street_line1, &place.street_line2, &place.city, &place.state, &place.country_code, &place.postal_code];
            lines.into_iter().filter(|line| !line.is_empty()).cloned().collect::<Vec<_>>().join(", ")
        });
        let info = [
            (Asked::Street, "payments_payment_address", "lng_payments_shipping_address", place.unwrap_or_default()),
            (Asked::Name, "payments_payment_name", "lng_payments_info_name", check.info.name.clone()),
            (Asked::Email, "payments_payment_email", "lng_payments_info_email", check.info.email_address.clone()),
            (Asked::Phone, "payments_payment_phone", "lng_payments_info_phone", check.info.phone_number.clone()),
        ];
        for (asked, picture, label, value) in info {
            if check.asks.contains(&asked) {
                body = body.child(goes(row(label, Some(picture), t(label), value), Self::ask_info, cx));
            }
        }
        if check.flexible {
            let title = check.ship().map(|option| option.title.clone()).unwrap_or_default();
            let label = t("lng_payments_shipping_method");
            body = body.child(goes(
                row("pay-shipping", Some("payments_payment_shipping"), label, title),
                |this, serial, window, cx| {
                    let known = this.checkout(serial).is_some_and(|check| check.info_id.is_some());
                    match known {
                        true => this.checkout_step(serial, Step::Shipping, window, cx),
                        false => this.ask_info(serial, window, cx),
                    }
                },
                cx,
            ));
        }
        if !check.terms.is_empty() {
            let label = tf("lng_payments_terms_agree", &[("link", t("lng_payments_terms_link"))]);
            let url = check.terms.clone();
            let read = crate::settings::window::row_link(
                t("lng_open_link"),
                cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.open_address(&url, cx)),
            );
            body = body.child(
                checkbox("pay-agree", label, check.agreed, pixels()).child(read).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(check) = this.checkout(serial) {
                            check.agreed = !check.agreed;
                        }
                        if let Some(bill) = this.star_bill(serial) {
                            bill.told = None;
                        }
                        cx.notify();
                    },
                )),
            );
        }
        body.children(check.notes.iter().map(|note| muted(note.clone())))
            .when(check.test, |el| el.child(muted(t("own_this_is_a_test").into())))
            .when(self.client().is_none(), |el| el.child(muted(t("own_this_is_an_example").into())))
    }

    // The example

    /// What the made-up chats sell
    fn demo_bill(&mut self, invoice: InputInvoice, cx: &mut Context<Self>) -> Page {
        crate::stars::demo::bill(self, invoice, cx)
    }
}

/// ConfirmSubscriptionBox: a channel that is entered for stars every month
pub fn join_page(invoice: InputInvoice, form: i64, channel: &str, count: i64, period: i32) -> Page {
    let price = format!("**{STAR} {}**", grouped(count.unsigned_abs().into()));
    let words = tf("lng_channel_invite_subscription_about", &[("channel", &format!("**{channel}**")), ("price", &price)]);
    let month = (28..=31).contains(&(period / 86400));
    Page::Spend(Spend {
        to: (0, channel.into()),
        title: t("lng_channel_invite_subscription_title").into(),
        words: if month { words } else { format!("{words}\n{}", repeats(period)) },
        price: count,
        action: Some(format!("{} \u{2022} {STAR} {count}", t("lng_channel_invite_subscription_button"))),
        what: What::Form { invoice, form, then: Then::Joined },
    })
}

/// A form for the made-up chats
pub fn demo_checkout(invoice: InputInvoice, title: &str, about: &str, seller: (i64, String)) -> Checkout {
    let part = |label: &str, amount| types::LabeledPricePart { label: label.into(), amount };
    let goods = !matches!(invoice, InputInvoice::Telegram(_));
    // The third message of the shop is a receipt.
    let paid = matches!(&invoice, InputInvoice::Message(place) if place.message_id == 3);
    let sold = match &invoice {
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::Stars(pack) }) => {
            (pack.currency.clone(), pack.amount)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::GiftedStars(pack) }) => {
            (pack.currency.clone(), pack.amount)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(gift) }) => {
            (gift.currency.clone(), gift.amount)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGiveaway(plan) }) => {
            (plan.currency.clone(), plan.amount)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::StarGiveaway(pack) }) => {
            (pack.currency.clone(), pack.amount)
        }
        _ => ("RUB".into(), 249_000),
    };
    let bill = types::Invoice {
        currency: sold.0,
        price_parts: if goods { vec![part("Фонарь", 299_000), part("Скидка", -50_000)] } else { vec![part(title, sold.1)] },
        max_tip_amount: if goods { 100_000 } else { 0 },
        suggested_tip_amounts: if goods { vec![10_000, 25_000, 50_000, 100_000] } else { Vec::new() },
        is_test: goods,
        need_name: goods,
        need_email_address: goods,
        need_shipping_address: goods,
        send_email_address_to_provider: goods,
        is_flexible: goods,
        terms_of_service_url: if goods { "https://example.com/terms".into() } else { String::new() },
        ..Default::default()
    };
    let description = types::FormattedText { text: about.into(), entities: Vec::new() };
    let regular = types::PaymentFormTypeRegular {
        invoice: bill,
        payment_provider_user_id: 0,
        payment_provider: enums::PaymentProvider::Stripe(types::PaymentProviderStripe {
            publishable_key: "pk_demo".into(),
            need_country: true,
            need_postal_code: true,
            need_cardholder_name: true,
        }),
        additional_payment_options: Vec::new(),
        saved_order_info: None,
        saved_credentials: vec![types::SavedCredentials { id: "1".into(), title: "Visa *4242".into() }],
        can_save_credentials: true,
        need_password: true,
    };
    let thing = types::ProductInfo { title: title.into(), description, photo: None };
    let mut check = Checkout::of(invoice, 0, thing, seller, regular).unwrap_or_else(|text| unreachable!("{text}"));
    check.provider = "Stripe".into();
    check.warn = goods;
    check.paid = paid.then(|| (model::now() - 7000, "Visa *4242".into()));
    check
}

/// An amount as it is typed: without the name of the currency and spaces
fn plain(amount: i64, currency: &str) -> String {
    let text = price(amount, currency);
    text.rsplit_once('\u{a0}').map_or(text.clone(), |(number, _)| number.replace('\u{a0}', ""))
}

/// Which field has to be filled in again
fn wrong_words(asked: Asked) -> String {
    say("own_star_bad_field", &[("field", &asked.words())])
}

fn muted(text: String) -> Div {
    div().mt(px(10.)).text_color(c("windowSubTextFg")).child(emoji::text(&text))
}

/// paymentsSectionButton: a picture, what it is, and what is known of it
fn row(id: impl Into<SharedString>, picture: Option<&'static str>, label: &'static str, value: String) -> Stateful<Div> {
    let button = div().id(id.into()).mx(px(-24.)).px(px(24.)).py(px(8.)).flex().items_center().gap(px(16.)).cursor_pointer();
    key_stop(button.hover(|s| s.bg(c("windowBgOver"))), "windowBgOver")
        .children(picture.map(|name| icon(name, c("menuIconFg"), pixels())))
        .child(
            div().min_w_0().flex_1().child(label).when(!value.is_empty(), |el| {
                el.child(div().text_color(c("windowSubTextFg")).child(emoji::text(&value)))
            }),
        )
}

/// One of several, with a circle before it
fn choice(id: (&'static str, usize), label: &str, value: Option<String>, on: bool) -> Stateful<Div> {
    let button = div().id(id).mx(px(-24.)).px(px(24.)).py(px(9.)).flex().items_center().gap(px(14.)).cursor_pointer();
    key_stop(button.hover(|s| s.bg(c("windowBgOver"))), "windowBgOver")
        .child(crate::kit::toggles::radio((id.0, id.1), on))
        .child(div().min_w_0().flex_1().truncate().child(emoji::text(label)))
        .children(value.map(|value| div().flex_none().text_color(c("windowSubTextFg")).child(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::enums::PaymentProvider;

    #[test]
    fn prices_are_exact() {
        let plain = |amount, currency| price(amount, currency).replace('\u{a0}', " ");
        assert_eq!(plain(29900, "RUB"), "299 ₽");
        assert_eq!(plain(123456789, "USD"), "1 234 567,89 $");
        assert_eq!(plain(5, "EUR"), "0,05 €");
        assert_eq!(plain(1500, "JPY"), "1 500 JPY");
        assert_eq!(plain(1005, "KWD"), "1,005 KWD");
        assert_eq!(plain(-5000, "RUB"), "−50 ₽");
        assert_eq!(plain(250, "XTR"), "250 ⭐");
        assert_eq!(plain(i64::MIN, "JPY"), "−9 223 372 036 854 775 808 JPY");
    }

    #[test]
    fn typed_sums_are_exact() {
        assert_eq!(typed_price("12,5", "RUB"), Some(1250));
        assert_eq!(typed_price("1 000.05", "USD"), Some(100_005));
        assert_eq!(typed_price("7", "JPY"), Some(7));
        assert_eq!(typed_price("0,001", "KWD"), Some(1));
        for (text, currency) in [("", "USD"), ("-5", "USD"), ("1,234", "USD"), ("1,5", "JPY"), ("1,2,3", "USD"), ("92233720368547758,08", "USD")] {
            assert_eq!(typed_price(text, currency), None, "{text}");
        }
        assert_eq!(super::plain(100_050, "RUB"), "1000,50");
        assert_eq!(typed_price(&super::plain(100_050, "RUB"), "RUB"), Some(100_050));
    }

    fn form(provider: PaymentProvider, amounts: &[i64], address: bool) -> Result<Checkout, String> {
        let part = |amount: &i64| types::LabeledPricePart { label: "part".into(), amount: *amount };
        let regular = types::PaymentFormTypeRegular {
            invoice: types::Invoice {
                currency: "RUB".into(),
                price_parts: amounts.iter().map(part).collect(),
                need_shipping_address: address,
                is_flexible: address,
                max_tip_amount: 500,
                ..Default::default()
            },
            payment_provider_user_id: 3,
            payment_provider: provider,
            additional_payment_options: Vec::new(),
            saved_order_info: None,
            saved_credentials: Vec::new(),
            can_save_credentials: false,
            need_password: false,
        };
        let invoice = InputInvoice::Name(types::InputInvoiceName { name: "a".into() });
        Checkout::of(invoice, 1, Default::default(), (2, "bot".into()), regular)
    }

    fn page(url: &str) -> PaymentProvider {
        PaymentProvider::Other(types::PaymentProviderOther { url: url.into() })
    }

    #[test]
    fn bills_are_clear_or_refused() {
        let check = form(page("https://pay.example/"), &[29900, -5000], false).ok().unwrap();
        assert_eq!(check.sum().replace('\u{a0}', " "), "249 ₽");
        assert_eq!(check.missing(), Some(Missing::Way));
        // Unsafe pages and strange sums
        assert!(form(page("http://pay.example/"), &[100], false).is_err());
        assert!(form(page("https://pay.example/"), &[i64::MAX, 1], false).is_err());
        assert!(form(page("https://pay.example/"), &[100, -100], false).is_err());
    }

    #[test]
    fn a_bill_belongs_to_one_giveaway_and_tells_of_another_sum() {
        let purpose = |amount, currency: &str| {
            let parameters = types::GiveawayParameters { boosted_chat_id: -5, ..Default::default() };
            InputInvoice::Telegram(types::InputInvoiceTelegram {
                purpose: TelegramPaymentPurpose::PremiumGiveaway(types::TelegramPaymentPurposePremiumGiveaway {
                    parameters,
                    currency: currency.into(),
                    amount,
                    winner_count: 3,
                    month_count: 3,
                }),
            })
        };
        let bill = |amount, currency: &str, draft| {
            let check = form(page("https://pay.example/"), &[29900], false).ok().unwrap();
            Checkout { invoice: purpose(amount, currency), ..check }.asked_by(draft)
        };
        let same = bill(29900, "RUB", 7);
        assert_eq!((same.giveaway(), same.other.as_str()), (Some((7, -5)), ""));
        // A later box for the same channel is another one.
        assert_ne!(bill(29900, "RUB", 9).giveaway(), same.giveaway());
        let other = bill(19900, "RUB", 7).other.replace('\u{a0}', " ");
        assert!(other.contains("299 ₽") && other.contains("199 ₽"), "{other}");
        assert!(!bill(29900, "EUR", 7).other.is_empty());
        // Nothing else is a giveaway, but it knows its box too.
        let mut other = form(page("https://pay.example/"), &[100], false).ok().unwrap().asked_by(7);
        assert!(other.draft == 7 && other.friend().is_none());
        // Who gets a gift is said before it is paid for.
        let (currency, amount) = ("USD".into(), 199);
        let gift = types::TelegramPaymentPurposeGiftedStars { user_id: 5, currency, amount, star_count: 100 };
        other.invoice = InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::GiftedStars(gift) });
        assert_eq!(other.friend(), Some(5));
        assert_eq!(form(page("https://pay.example/"), &[100], false).ok().unwrap().asked_by(7).giveaway(), None);
    }

    #[test]
    fn nothing_is_paid_before_everything_is_known() {
        let mut check = form(page("https://pay.example/"), &[10000], true).ok().unwrap();
        check.terms = "https://example.com".into();
        check.warn = true;
        assert_eq!(check.missing(), Some(Missing::Info));
        check.info_id = Some("1".into());
        assert_eq!(check.missing(), Some(Missing::Shipping));
        let part = types::LabeledPricePart { label: "post".into(), amount: 350 };
        check.shipping = vec![types::ShippingOption { id: "1".into(), title: "post".into(), price_parts: vec![part] }];
        check.sent = Some(0);
        assert_eq!(check.missing(), Some(Missing::Way));
        check.card = Some(("card".into(), "{}".into()));
        assert_eq!(check.missing(), Some(Missing::Terms));
        check.agreed = true;
        assert_eq!(check.missing(), Some(Missing::Warning));
        check.warn = false;
        assert_eq!(check.missing(), None);
        // The tip and the way of sending are a part of what the button says.
        check.tip = 50;
        assert_eq!(check.total(), Some(10400));
        check.tip = i64::MAX;
        assert_eq!(check.total(), None);
    }
}
