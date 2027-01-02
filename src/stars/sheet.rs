//! The boxes about stars and payments. All of them are `Dialog::Pay`: what one
//! shows is its `Page`, and what all of them share is here, above all the way
//! that a payment goes from the press of the button to the answer.

use super::{Amount, STAR, earn, ledger, messages, react, topup};
use crate::{
    bots::pay::Checkout,
    kit::{
        anim,
        boxes::{Dialog, heading},
        emoji,
        icons::icon,
        input::TextInput,
        lang::{say, t, tn},
        theme::c,
    },
    messages::reactions::pixels,
    ui::{Rustgram, avatar, key_stop},
};
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, FontWeight, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use std::{
    cell::RefCell,
    collections::HashSet,
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{InputInvoice, PaymentResult, TelegramPaymentPurpose},
    types::{self, Error},
};

/// How long Telegram may think before the box says that nothing is known yet
const PATIENCE: Duration = Duration::from_secs(12);
/// How long a box is only read, and its button does nothing
const GRACE: Duration = Duration::from_millis(500);
/// boxWideWidth
pub const WIDE: f32 = 364.;

/// The number of the last box in all the windows: the answer to one that is
/// closed may be told in another
static SERIAL: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// What is being paid for right now, with the client of the account
    static PAYING: RefCell<HashSet<(i32, String)>> = RefCell::default();
}

/// Held until a payment is answered. The same invoice may be open in another
/// window, or once more in this one, and it is not paid there meanwhile.
pub struct Paying((i32, String));

impl Paying {
    pub fn begin(client: i32, invoice: &InputInvoice) -> Option<Self> {
        Self::of(client, match invoice {
            // Other words with the same gift are no other gift.
            InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(gift) }) => {
                format!("premium gift {} {}", gift.user_id, gift.month_count)
            }
            _ => format!("{invoice:?}"),
        })
    }

    /// The same for what has no invoice, by a name of its own
    pub fn of(client: i32, what: String) -> Option<Self> {
        let key = (client, what);
        // Made only when it is held: one that is dropped here would let go what another holds.
        PAYING.with_borrow_mut(|all| all.insert(key.clone())).then(|| Self(key))
    }
}

impl Drop for Paying {
    fn drop(&mut self) {
        PAYING.with_borrow_mut(|all| all.remove(&self.0));
    }
}

#[derive(Clone)]
pub struct Bill {
    /// Another number for every box, so that an answer finds the one that has asked
    pub serial: u64,
    pub page: Page,
    /// Since when it can be read
    pub since: Instant,
    /// Since when it waits for Telegram. Until the answer the button does nothing.
    pub busy: Option<Instant>,
    /// What went wrong, or that nothing is known
    pub told: Option<String>,
    /// Nobody knows how the last payment has ended. Nothing more is paid from
    /// here before Telegram has told how things stand.
    pub lost: bool,
    /// The window of the mini app that has asked, and how it calls the invoice
    pub slug: Option<(u64, String)>,
}

#[derive(Clone)]
pub enum Page {
    /// An invoice in money
    Invoice(Box<Checkout>),
    /// Something for stars
    Spend(Spend),
    /// Packages of stars
    TopUp(topup::TopUp),
    /// Whom to give stars: the search over the contacts
    Friends(Entity<TextInput>),
    React(react::React),
    Deal(Box<ledger::Deal>),
    Subscription(ledger::Subscription),
    /// How much the photos and videos of a new post cost
    Price(Entity<TextInput>),
    /// Whether somebody may write for free from now on
    Fee(messages::Fee),
    Earn(Box<earn::Earn>),
    Withdraw(earn::Withdraw),
    Gift(Box<crate::gifts::Page>),
    /// Everything about Telegram Premium: src/premium
    Premium(Box<crate::premium::Sheet>),
    /// A post that is suggested to a channel: src/suggest
    Suggest(Box<crate::suggest::Sheet>),
}

/// A question whether to give stars for something. SendCreditsBox and
/// ShowSendPaidConfirm
#[derive(Clone)]
pub struct Spend {
    /// Whose picture is over it, and the name that goes with it
    pub to: (i64, String),
    pub title: String,
    /// With `**bold**` words
    pub words: String,
    pub price: i64,
    /// What the button says instead of the price
    pub action: Option<String>,
    pub what: What,
}

/// What the stars of a `Spend` are given for
#[derive(Clone)]
pub enum What {
    /// The form that Telegram has given for an invoice. The price belongs to it.
    Form { invoice: tdlib_rs::enums::InputInvoice, form: i64, then: Then },
    Messages(messages::Asked),
}

/// What is told when a form is paid
#[derive(Clone)]
pub enum Then {
    Paid,
    Media,
    Joined,
}

impl Bill {
    /// What makes two of them the same box
    pub fn kind(&self) -> impl PartialEq + use<> {
        // Which of the pages about gifts or Premium it is
        let inner = match &self.page {
            Page::Gift(page) => (Some(std::mem::discriminant(&**page)), None),
            Page::Premium(sheet) => (None, Some(std::mem::discriminant(&**sheet))),
            _ => (None, None),
        };
        (std::mem::discriminant(&self.page), inner)
    }

    /// Where the keys go when it opens
    pub fn focus(&self, cx: &gpui::App) -> Option<FocusHandle> {
        let field = match &self.page {
            Page::Price(field) | Page::Friends(field) => Some(field.clone()),
            Page::Withdraw(withdraw) => Some(withdraw.first()),
            Page::Invoice(check) => check.first_field(),
            Page::Gift(page) => page.field(),
            Page::Suggest(sheet) => sheet.first_field(),
            _ => None,
        };
        field.map(|field| field.focus_handle(cx))
    }

    /// Whether something waits for the money besides the box
    pub fn is_asked_by_app(&self) -> bool {
        self.slug.is_some()
    }

    pub fn is_invoice(&self) -> bool {
        matches!(self.page, Page::Invoice(_))
    }

    pub fn new(serial: u64, page: Page) -> Self {
        Self { serial, page, since: Instant::now(), busy: None, told: None, lost: false, slug: None }
    }

    /// Whether the main button may do its work now. A page or a message may
    /// have opened the box under the mouse, so the first moment does not
    /// count, and neither does a press before the last one is answered.
    pub fn may_press(&mut self) -> bool {
        if self.busy.is_some() {
            return false;
        }
        if self.since.elapsed() < GRACE {
            // Whoever clicks without a pause has not read it yet.
            self.since = Instant::now();
            return false;
        }
        if !self.lost {
            self.told = None;
        }
        true
    }

    /// What was sent is answered.
    fn tell(&mut self, text: String) {
        (self.told, self.busy) = (Some(text), None);
        // The words are read before the button can be pressed again.
        self.since = Instant::now();
    }

    /// Something could not be read. What is on its way to Telegram goes on,
    /// and words about how that has ended stay.
    pub fn tell_unread(&mut self, text: String) {
        self.told.get_or_insert(text);
    }

    /// The answer to a payment was lost: how things stand is asked now, and
    /// until that is known the button pays nothing.
    pub fn lose(&mut self, text: String) {
        (self.told, self.lost, self.busy) = (Some(text), true, Some(Instant::now()));
    }

    /// That question was answered, or not.
    pub fn found(&mut self, known: bool) {
        (self.lost, self.busy, self.since) = (self.lost && !known, None, Instant::now());
    }
}

/// What an error says about the money
#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Telegram has said no: nothing was paid.
    Refused(String),
    /// There are not enough stars.
    Poor,
    /// The form is too old, or its price has changed.
    Stale,
    /// The connection was lost on the way. Nobody knows whether it was paid.
    Unknown,
}

/// `stars` tells whether no card was in it.
pub fn verdict(error: &Error, stars: bool) -> Verdict {
    let known = |key: &'static str| Verdict::Refused(t(key).into());
    // TDLib writes it as Telegram does, or as words of its own.
    let message = error.message.as_str();
    match message {
        "BALANCE_TOO_LOW" => Verdict::Poor,
        "Have not enough Telegram Stars" => Verdict::Poor,
        "FORM_EXPIRED" | "FORM_ID_EXPIRED" | "FORM_ID_INVALID" | "STARS_FORM_AMOUNT_MISMATCH" => Verdict::Stale,
        "PAYMENT_FAILED" | "PAYMENT_CREDENTIALS_INVALID" => known("lng_payments_payment_failed"),
        "BOT_PRECHECKOUT_FAILED" if stars => known("lng_payments_precheckout_stars_failed"),
        "BOT_PRECHECKOUT_TIMEOUT" if stars => known("lng_payments_precheckout_stars_timeout"),
        "BOT_PRECHECKOUT_FAILED" => known("lng_payments_precheckout_failed"),
        "BOT_PRECHECKOUT_TIMEOUT" => known("lng_payments_precheckout_timeout"),
        "INVOICE_ALREADY_PAID" => known("lng_payments_already_paid"),
        _ if error.code >= 500 || error.code <= 0 || message.contains("imeout") || message == "Request aborted" => {
            Verdict::Unknown
        }
        _ => Verdict::Refused(say("own_the_payment_did_not", &[("message", &message)])),
    }
}

impl Rustgram {
    /// Opens a box. Nothing is asked behind the passcode.
    pub fn star_open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.star_open_for(page, None, window, cx)
    }

    pub fn star_open_for(
        &mut self,
        page: Page,
        slug: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        if crate::app::lock::on() {
            return 0;
        }
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed) + 1;
        let bill = Bill { slug, ..Bill::new(serial, page) };
        self.ask(Dialog::Pay(Box::new(bill)), window, cx);
        serial
    }

    /// A box that is still open, on top or under another one
    pub fn star_bill(&mut self, serial: u64) -> Option<&mut Bill> {
        self.open_box(move |dialog| match dialog {
            Dialog::Pay(bill) if bill.serial == serial => Some(&mut **bill),
            _ => None,
        })
    }

    /// The first open box whose page `pick` knows
    pub fn star_page_of<T>(&mut self, pick: impl Fn(&mut Page) -> Option<&mut T>) -> Option<&mut T> {
        self.open_box(move |dialog| match dialog {
            Dialog::Pay(bill) => pick(&mut bill.page),
            _ => None,
        })
    }

    pub fn star_close(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(|dialog| matches!(dialog, Dialog::Pay(bill) if bill.serial == serial), window, cx);
        cx.notify();
    }

    /// Another account comes in front, or the passcode: no box stays that
    /// could be paid by whoever sits there next. What was sent already is
    /// answered in this account all the same.
    pub fn star_leave(&mut self, cx: &mut Context<Self>) {
        let open = self.open_box(|dialog| matches!(dialog, Dialog::Pay(_)).then_some(dialog)).is_some();
        if open {
            self.cancel_pending();
            self.drop_boxes();
        }
        // The page where a bank makes sure stays: a payment waits for it.
        self.close_web(crate::bots::webapp::Kind::Card, cx);
        self.bill = None;
        cx.notify();
    }

    /// The bank wants to make sure of a payment. Its page belongs to the main
    /// window: others are closed by the user and by the passcode.
    pub fn star_verify(&mut self, url: String, cx: &mut Context<Self>) {
        let open = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.stars.verify = Some(url);
            this.star_unlocked(window, cx);
        };
        match self.windows.main_of(self.number) {
            Some(main) => cx.defer(move |cx| {
                let _ = main.update(cx, |main, cx| main.star_with_window(cx, open));
            }),
            None => self.star_with_window(cx, open),
        }
    }

    /// Opens the page of the bank, also once more after the passcode, which
    /// has closed it.
    pub fn star_unlocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.stars.verify.clone().filter(|_| !crate::app::lock::on()) else { return };
        let page = crate::bots::webview::Page::Url(url);
        self.show_page(crate::bots::webapp::Kind::Check, t("own_confirmation").into(), page, None, 0, window, cx);
    }

    /// Something is told in the box, or in a toast when it is closed.
    pub fn star_tell(&mut self, serial: u64, text: String, cx: &mut Context<Self>) {
        match self.star_bill(serial) {
            Some(bill) => {
                bill.tell(text);
                cx.notify();
            }
            None => self.notify_user(text, cx),
        }
    }

    /// The same for what was only to be read for the box
    pub fn star_unread(&mut self, serial: u64, error: &Error, cx: &mut Context<Self>) {
        if let Some(bill) = self.star_bill(serial) {
            bill.tell_unread(crate::settings::account::explain(&error.message));
            cx.notify();
        }
    }

    fn star_may_press(&mut self, serial: u64, cx: &mut Context<Self>) -> bool {
        let may = self.star_bill(serial).is_some_and(Bill::may_press);
        if may {
            cx.notify();
        }
        may
    }

    /// The main button of a box was pressed.
    pub fn star_press(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.star_may_press(serial, cx) {
            return;
        }
        let Some(page) = self.star_bill(serial).map(|bill| bill.page.clone()) else { return };
        match page {
            Page::Invoice(_) => self.pay_next(serial, window, cx),
            Page::Spend(spend) => self.star_spend(serial, spend, window, cx),
            Page::React(react) => self.star_react(serial, react, window, cx),
            Page::Subscription(sub) => self.star_turn_subscription(serial, sub, window, cx),
            Page::Price(field) => self.star_set_price(serial, field, window, cx),
            Page::Fee(fee) => self.star_drop_fee(serial, fee, window, cx),
            Page::Withdraw(withdraw) => self.star_withdraw(serial, withdraw, window, cx),
            Page::Gift(page) => self.gift_press(serial, *page, window, cx),
            Page::Premium(sheet) => self.premium_press(serial, *sheet, window, cx),
            Page::Suggest(sheet) => self.suggest_press_sheet(serial, *sheet, window, cx),
            Page::TopUp(_) | Page::Friends(_) | Page::Deal(_) | Page::Earn(_) => self.star_close(serial, window, cx),
        }
    }

    /// Sends a request of the main button. The box is busy until the answer,
    /// and nothing is ever sent again by itself.
    pub fn star_wait<T: 'static>(
        &mut self,
        serial: u64,
        request: impl Future<Output = T> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let main = self.windows.main_of(self.number);
        let began = Instant::now();
        if let Some(bill) = self.star_bill(serial) {
            bill.busy = Some(began);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                // What is not known about the last payment is more than that.
                if let Some(bill) = this.star_bill(serial).filter(|bill| bill.busy == Some(began) && !bill.lost) {
                    bill.told = Some(t("own_star_no_answer").into());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let mut left = Some((request.await, done));
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(bill) = this.star_bill(serial) {
                    bill.busy = None;
                    if !bill.lost {
                        bill.told = None;
                    }
                }
                if let Some((answer, done)) = left.take() {
                    done(this, answer, window, cx);
                }
                cx.notify();
            });
            // The window is closed. The main one tells how it ended.
            if let (Some((answer, done)), Some(main)) = (left, main) {
                let _ = main.update(cx, |main, cx| {
                    main.star_with_window(cx, move |main, window, cx| done(main, answer, window, cx));
                });
            }
        })
        .detach();
    }

    /// Telegram has not taken a payment, or its answer was lost.
    pub fn star_wrong(&mut self, serial: u64, error: &Error, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.star_bill(serial).map(|bill| bill.page.clone());
        let verdict = verdict(error, !matches!(page, Some(Page::Invoice(_))));
        match (verdict, page) {
            (Verdict::Poor, Some(Page::Spend(spend))) => {
                self.star_reread(cx);
                self.star_top_up(spend.price, topup::why(&spend), window, cx);
            }
            (Verdict::Poor, Some(Page::React(react))) => {
                self.star_reread(cx);
                self.star_top_up(react.count(), topup::Why::Reaction(self.chat_name(react.chat)), window, cx);
            }
            (Verdict::Poor, _) => self.star_tell(serial, t("own_not_enough_stars_on").into(), cx),
            (Verdict::Stale, Some(page)) => self.star_renew(serial, page, window, cx),
            (Verdict::Stale, None) => self.star_tell(serial, t("own_star_stale").into(), cx),
            (Verdict::Unknown, _) => {
                self.star_reread(cx);
                self.star_tell(serial, t("own_star_unknown").into(), cx);
            }
            (Verdict::Refused(text), _) => {
                self.app_payment(serial, "failed");
                self.star_tell(serial, text, cx)
            }
        }
    }

    /// The form of an invoice is asked for anew. The price in the box becomes
    /// the new one, and it takes another press to pay that.
    fn star_renew(&mut self, serial: u64, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let invoice = match &page {
            Page::Invoice(check) if check.draft != 0 => {
                self.star_close(serial, window, cx);
                self.raffle_new_bill(check.draft, check.invoice(), window, cx);
                return self.notify_user(t("own_star_stale").into(), cx);
            }
            Page::Spend(Spend { what: What::Form { invoice, .. }, .. }) => invoice.clone(),
            Page::Invoice(check) => check.invoice(),
            _ => return self.star_tell(serial, t("own_star_stale").into(), cx),
        };
        let slug = self.star_bill(serial).and_then(|bill| bill.slug.clone());
        self.star_close_quietly(serial);
        self.load_bill(invoice, slug, window, cx);
        self.notify_user(t("own_star_stale").into(), cx);
    }

    /// Takes a box away that another one of its kind follows at once
    fn star_close_quietly(&mut self, serial: u64) {
        if matches!(&self.dialog, Some(Dialog::Pay(bill)) if bill.serial == serial) {
            self.dialog = None;
        }
    }

    /// The button of a question about stars
    fn star_spend(&mut self, serial: u64, spend: Spend, window: &mut Window, cx: &mut Context<Self>) {
        let demo = self.client().is_none();
        if self.stars.lacks(spend.price) > 0 {
            return self.star_top_up(spend.price, topup::why(&spend), window, cx);
        }
        match spend.what.clone() {
            What::Messages(asked) => {
                self.star_close(serial, window, cx);
                self.star_messages_agreed(asked, window, cx);
            }
            What::Form { then, .. } if demo => {
                self.stars.own = Some(self.stars.balance() - Amount::whole(spend.price));
                self.star_spent(serial, &spend, &then, window, cx);
            }
            What::Form { invoice, form, then } => {
                let Some(client) = self.client() else { return };
                let Some(paying) = Paying::begin(client, &invoice) else {
                    return self.star_tell(serial, t("own_star_no_answer").into(), cx);
                };
                let request = async move {
                    let _paying = paying;
                    // PLACE OF PAYMENT: stars for an invoice, media, a channel or a bot
                    let none = String::new;
                    tdlib_rs::functions::send_payment_form(invoice, form, none(), none(), None, 0, client).await
                };
                self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
                    Ok(PaymentResult::PaymentResult(answer)) if answer.success => {
                        this.star_spent(serial, &spend, &then, window, cx)
                    }
                    // Stars never need a page of a bank.
                    Ok(_) => this.star_tell(serial, t("own_star_unknown").into(), cx),
                    Err(error) => this.star_wrong(serial, &error, window, cx),
                });
            }
        }
    }

    /// The stars are given.
    fn star_spent(&mut self, serial: u64, spend: &Spend, then: &Then, window: &mut Window, cx: &mut Context<Self>) {
        // The app hears of it before its box is closed, which would cancel it.
        let slug = self.star_bill(serial).and_then(|bill| bill.slug.take());
        self.tell_app(&slug, "paid");
        if slug.is_some() {
            self.web_pending = None;
        }
        self.star_close(serial, window, cx);
        let (count, name) = (spend.price, spend.to.1.as_str());
        let text = match then {
            Then::Paid => say("own_paid", &[("total", &format!("{count} {STAR}"))]),
            Then::Joined => say("own_star_joined", &[("title", &name)]),
            Then::Media => {
                let text = tn("lng_credits_media_done_text", count, &[("chat", name)]).replace("**", "");
                format!("{}\n{text}", t("lng_credits_media_done_title"))
            }
        };
        self.notify_user(text, cx);
        if let (true, What::Form { invoice, .. }) = (self.client().is_none(), &spend.what) {
            self.star_demo_paid(invoice, cx);
        }
    }

    // What the boxes look like

    /// The whole box: its title, what is in it, and its buttons
    pub fn pay_box(&self, bill: &Bill, cx: &mut Context<Self>) -> Div {
        match &bill.page {
            Page::Invoice(check) => self.checkout_box(bill, check, cx),
            Page::Spend(spend) => self.spend_box(bill, spend, cx),
            Page::TopUp(topup) => self.topup_box(bill, topup, cx),
            Page::Friends(query) => self.friends_box(bill, query, cx),
            Page::React(react) => self.react_box(bill, react, cx),
            Page::Deal(deal) => self.deal_box(bill, deal, cx),
            Page::Subscription(sub) => self.subscription_box(bill, sub, cx),
            Page::Price(field) => self.price_box(bill, field, cx),
            Page::Fee(fee) => self.fee_box(bill, fee, cx),
            Page::Earn(earn) => self.earn_box(bill, earn, cx),
            Page::Withdraw(withdraw) => self.withdraw_box(bill, withdraw, cx),
            Page::Gift(page) => self.gift_box(bill, page, cx),
            Page::Premium(sheet) => self.premium_box(bill, sheet, cx),
            Page::Suggest(sheet) => self.suggest_box(bill, sheet, cx),
        }
    }

    fn spend_box(&self, bill: &Bill, spend: &Spend, cx: &mut Context<Self>) -> Div {
        let (id, name) = (spend.to.0, spend.to.1.as_str());
        let label = spend
            .action
            .clone()
            .unwrap_or_else(|| tn("lng_credits_box_out_confirm", spend.price, &[("emoji", STAR)]));
        let photo = self.star_photo(id);
        self.star_sheet(bill, cx)
            .child(div().mt(px(22.)).flex().justify_center().child(avatar(id, name, photo.as_ref(), 80.)))
            .child(title(&spend.title))
            .child(centered(emoji::rich(&spend.words)))
            .children(match &spend.what {
                What::Messages(asked) => self.star_always(bill, asked, cx),
                What::Form { .. } => None,
            })
            .child(self.star_button(bill, label, cx))
            .child(terms("star-terms", "lng_credits_box_out_about", "lng_payments_terms_link", cx))
    }

    /// The picture of a person or chat
    pub fn star_photo(&self, id: i64) -> Option<std::path::PathBuf> {
        let chat = self.chat(id).and_then(|chat| chat.photo.clone());
        chat.or_else(|| self.files.get(&self.people.get(&id)?.photo).cloned())
    }

    /// An empty box of the wide kind, with the cross and the balance over it:
    /// boostBox and AddBalanceWidget
    pub fn star_sheet(&self, bill: &Bill, cx: &mut Context<Self>) -> Div {
        let own = self.stars.own.map(|own| {
            div()
                .absolute()
                .left(px(18.))
                .top(px(12.))
                .text_size(px(12.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t("lng_credits_summary_balance")))
                .child(emoji::text(&format!("{STAR} {}", own.text())))
        });
        div().relative().flex().flex_col().pb(px(12.)).children(own).child(cross(bill.serial, cx))
    }

    /// A box with an ordinary title
    pub fn star_plain(&self, bill: &Bill, name: &'static str, cx: &mut Context<Self>) -> Div {
        div().relative().flex().flex_col().pb(px(12.)).child(heading(name)).child(cross(bill.serial, cx))
    }

    /// What went wrong, or that nothing is known yet
    pub fn star_told(&self, bill: &Bill) -> Option<Div> {
        let told = bill.told.clone()?;
        Some(div().px(px(2.)).pb(px(10.)).text_center().text_color(c("attentionButtonFg")).child(told))
    }

    /// The main button over the whole width, with what went wrong above it.
    /// While Telegram thinks it turns and cannot be pressed.
    pub fn star_button(&self, bill: &Bill, label: impl Into<SharedString>, cx: &mut Context<Self>) -> Div {
        let (serial, busy, label) = (bill.serial, bill.busy.is_some(), label.into());
        let told = self.star_told(bill);
        div().px(px(22.)).pt(px(16.)).pb(px(10.)).children(told).child(big_button("star-ok", &label, busy).on_click(
            cx.listener(move |this, _, window, cx| this.star_press(serial, window, cx)),
        ))
    }
}

/// defaultActiveButton of paidReactBox: 42 high
pub fn big_button(id: &'static str, label: &str, busy: bool) -> Stateful<Div> {
    let button = div()
        .id(id)
        .relative()
        .h(px(42.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .bg(c("activeButtonBg"))
        .text_color(c("activeButtonFg"))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD);
    if busy {
        return button.child(anim::infinite_radial("star-busy", 20., 2., c("activeButtonFg")));
    }
    key_stop(button.cursor_pointer().hover(|s| s.bg(c("activeButtonBgOver"))), "activeButtonBgOver")
        .child(anim::ripple_of("ripple", anim::Shape::Rounded(6.), "activeButtonBgRipple"))
        .child(emoji::text(label))
}

/// boxTitleClose
pub fn cross(serial: u64, cx: &mut Context<Rustgram>) -> Stateful<Div> {
    cross_of(serial, "boxTitleCloseFg", cx)
}

/// The same over a colour of its own
pub fn cross_of(serial: u64, color: &'static str, cx: &mut Context<Rustgram>) -> Stateful<Div> {
    cross_sign(color).on_click(cx.listener(move |this, _, window, cx| this.star_close(serial, window, cx)))
}

pub fn cross_sign(color: &'static str) -> Stateful<Div> {
    div()
        .id("star-cross")
        .absolute()
        .right(px(6.))
        .top(px(6.))
        .size(px(36.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
        .child(icon("box_button_close", c(color), pixels()))
}

/// boostCenteredTitle
pub fn title(text: &str) -> Div {
    div()
        .mt(px(16.))
        .px(px(24.))
        .text_center()
        .text_size(px(17.))
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("boxTitleFg"))
        .child(emoji::text(text))
}

/// boostText
pub fn centered(words: impl IntoElement) -> Div {
    div().mt(px(6.)).px(px(28.)).text_center().line_height(px(20.)).child(words)
}

/// Words with a link to the rules at their end
pub fn terms(
    id: &'static str,
    words: &'static str,
    link: &'static str,
    cx: &mut Context<Rustgram>,
) -> Div {
    let link = t(link);
    let text = crate::kit::lang::tf(words, &[("link", link)]);
    let press = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
        this.open_address(t("lng_credits_summary_options_about_url"), cx)
    });
    crate::settings::window::note_link(id, text, link, press)
        .pt(px(2.))
        .text_center()
        .text_size(px(12.))
}

/// Why a password was not taken
pub fn password_words(message: &str) -> String {
    let message = if message == "PASSWORD_EMPTY" { "PASSWORD_HASH_INVALID" } else { message };
    crate::settings::account::explain(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invoice_is_not_paid_twice_at_once() {
        let invoice = |name: &str| {
            InputInvoice::Name(tdlib_rs::types::InputInvoiceName { name: name.into() })
        };
        let first = Paying::begin(1, &invoice("a"));
        assert!(first.is_some() && Paying::begin(1, &invoice("a")).is_none());
        // The second press has let nothing go, so the third one fails too.
        assert!(Paying::begin(1, &invoice("a")).is_none());
        // Another invoice, and the same one for another account
        assert!(Paying::begin(1, &invoice("b")).is_some() && Paying::begin(2, &invoice("a")).is_some());
        drop(first);
        assert!(Paying::begin(1, &invoice("a")).is_some());
    }

    #[test]
    fn premium_is_not_given_twice_at_once_whatever_goes_with_it() {
        let gift = |user_id, month_count, text: &str| {
            let text = types::FormattedText { text: text.into(), entities: Vec::new() };
            let gift = types::TelegramPaymentPurposePremiumGift { currency: "USD".into(), amount: 1_199, user_id, month_count, text };
            InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(gift) })
        };
        let first = Paying::begin(-7, &gift(2, 3, "a"));
        assert!(first.is_some() && Paying::begin(-7, &gift(2, 3, "b")).is_none());
        assert!(Paying::begin(-7, &gift(3, 3, "a")).is_some() && Paying::begin(-7, &gift(2, 6, "a")).is_some());
        drop(first);
        assert!(Paying::begin(-7, &gift(2, 3, "b")).is_some());
    }

    /// A box that is open for a while already
    fn read(serial: u64) -> Bill {
        let since = Instant::now().checked_sub(GRACE * 2).unwrap();
        Bill { since, ..Bill::new(serial, Page::Premium(Box::new(crate::premium::Sheet::Boost(Default::default())))) }
    }

    #[test]
    fn what_could_not_be_read_says_nothing_about_a_payment() {
        let mut bill = read(1);
        bill.busy = Some(Instant::now());
        bill.tell_unread("offline".into());
        // The request goes on, and its button still waits.
        assert!(bill.busy.is_some() && !bill.may_press());
        bill.tell("unknown".into());
        // The words are read first: the second of two quick presses does nothing.
        assert!(bill.busy.is_none() && !bill.may_press());
        bill.tell_unread("offline".into());
        assert_eq!(bill.told.as_deref(), Some("unknown"));
    }

    #[test]
    fn a_lost_payment_is_looked_at_before_the_next_one() {
        let mut bill = read(1);
        bill.lose("unknown".into());
        assert!(!bill.may_press());
        bill.found(false);
        bill.since = read(1).since;
        // The press asks again, and the words stay.
        assert!(bill.may_press() && bill.lost && bill.told.is_some());
        bill.found(true);
        assert!(!bill.lost && bill.busy.is_none() && bill.told.is_some() && !bill.may_press());
    }

    #[test]
    fn a_lost_answer_is_not_a_refusal() {
        let verdict = |code, message: &str| verdict(&Error { code, message: message.into() }, true);
        assert_eq!(verdict(400, "BALANCE_TOO_LOW"), Verdict::Poor);
        assert_eq!(verdict(400, "FORM_EXPIRED"), Verdict::Stale);
        for (code, message) in [(500, "Request aborted"), (500, "INTERNAL"), (503, "Timeout"), (-503, "Timeout"), (0, "")] {
            assert_eq!(verdict(code, message), Verdict::Unknown, "{code} {message}");
        }
        assert!(matches!(verdict(400, "BOT_PRECHECKOUT_FAILED"), Verdict::Refused(_)));
        assert!(matches!(verdict(403, "CHAT_FORBIDDEN"), Verdict::Refused(text) if text.contains("CHAT_FORBIDDEN")));
    }
}
