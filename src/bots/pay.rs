//! Paying bots. The user always sees who gets how much and presses the button.
//! Cards are entered on the page of the payment provider, never in this program.

use crate::{
    kit::{self, boxes::Dialog},
    ui::Rustgram,
    kit::theme::c,
    bots::webapp::{Kind, Pending, theme},
    bots::webview::Page,
};
use gpui::{Context, Div, FontWeight, SharedString, Window, div, prelude::*, px};
use serde_json::json;
use std::time::Instant;
use tdlib_rs::{
    enums::{self, InputCredentials, InputInvoice, PaymentFormType, PaymentProvider},
    functions, types,
};

/// What is about to be paid.
#[derive(Clone)]
pub struct Bill {
    invoice: InputInvoice,
    form: i64,
    title: String,
    about: String,
    seller: String,
    /// What the price is made of
    parts: Vec<(String, String)>,
    total: String,
    /// Stars are paid without a card.
    stars: bool,
    /// Names and addresses of the pages that ask for a card, and the chosen one
    pages: Vec<(String, String)>,
    page: usize,
    /// What the user sees of the card, and what the provider gets
    card: Option<(String, String)>,
    notes: Vec<String>,
    /// The window of the mini app that has asked, and how it calls the invoice
    slug: Option<(u64, String)>,
    /// Since when it can be read
    since: Instant,
}

impl Bill {
    /// The main button of the box
    pub fn action(&self) -> &'static str {
        if self.stars || self.card.is_some() { "Заплатить" } else { "Указать карту" }
    }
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
    let whole = whole.to_string();
    let mut text = if amount < 0 { "−".to_string() } else { String::new() };
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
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

fn bill(
    form: types::PaymentForm,
    invoice: InputInvoice,
    seller: String,
    slug: Option<(u64, String)>,
) -> Result<Bill, String> {
    let mut bill = Bill {
        invoice,
        form: form.id,
        title: form.product_info.title,
        about: form.product_info.description.text,
        seller,
        parts: Vec::new(),
        total: String::new(),
        stars: true,
        pages: Vec::new(),
        page: 0,
        card: None,
        notes: Vec::new(),
        slug,
        since: Instant::now(),
    };
    match form.r#type {
        PaymentFormType::Stars(stars) => bill.total = price(stars.star_count, "XTR"),
        PaymentFormType::StarSubscription(stars) => {
            bill.total = price(stars.pricing.star_count, "XTR");
            bill.notes.push(repeats(stars.pricing.period));
        }
        PaymentFormType::Regular(regular) => {
            let invoice = regular.invoice;
            if invoice.need_name
                || invoice.need_phone_number
                || invoice.need_email_address
                || invoice.need_shipping_address
                || invoice.is_flexible
            {
                return Err("Для этой покупки нужны адрес или контакты. \
                    Оформите её в официальном приложении"
                    .into());
            }
            bill.stars = false;
            if let PaymentProvider::Other(provider) = regular.payment_provider {
                bill.pages.push(("Банковская карта".into(), provider.url));
            }
            let more = regular.additional_payment_options;
            bill.pages.extend(more.into_iter().map(|option| (option.title, option.url)));
            bill.pages.retain(|(_, url)| url.starts_with("https://"));
            if bill.pages.is_empty() {
                return Err("Этот способ оплаты пока не поддерживается. \
                    Оплатите в официальном приложении"
                    .into());
            }
            let mut total = 0i64;
            for part in &invoice.price_parts {
                total = total.checked_add(part.amount).ok_or("Счёт составлен неправильно")?;
                bill.parts.push((part.label.clone(), price(part.amount, &invoice.currency)));
            }
            if total <= 0 {
                return Err("Счёт составлен неправильно".into());
            }
            bill.total = price(total, &invoice.currency);
            if invoice.is_test {
                bill.notes.push("Это проверочный счёт, деньги не спишутся".into());
            }
            if invoice.subscription_period > 0 {
                bill.notes.push(repeats(invoice.subscription_period));
            }
            for terms in
                [invoice.recurring_payment_terms_of_service_url, invoice.terms_of_service_url]
            {
                if !terms.is_empty() {
                    bill.notes.push(format!("Оплачивая, вы принимаете условия: {terms}"));
                }
            }
        }
    }
    Ok(bill)
}

/// How often a subscription is paid
fn repeats(seconds: i32) -> String {
    let days = seconds / 86400;
    match days {
        28..=31 => "Это подписка: сумма списывается каждый месяц".into(),
        _ => format!("Это подписка: сумма списывается раз в {days} дн."),
    }
}

impl Rustgram {
    /// The "Pay" button under a message.
    pub fn open_bill(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let invoice = types::InputInvoiceMessage { chat_id: chat, message_id: message };
        self.load_bill(InputInvoice::Message(invoice), None, window, cx);
    }

    /// An invoice by its name, from a link or a mini app.
    pub fn open_invoice(
        &mut self,
        name: String,
        app: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if app && (self.web_pending.is_some() || self.dialog.is_some()) {
            let answer = json!({ "slug": name, "status": "cancelled" });
            self.answer_app("invoice_closed", answer);
            return;
        }
        let slug = self.web_app.as_ref().filter(|_| app).map(|web| (web.serial, name.clone()));
        if slug.is_some() {
            // One at a time, from the first request on
            self.web_pending = Some(Pending::Invoice(name.clone()));
        }
        let invoice = InputInvoice::Name(types::InputInvoiceName { name });
        self.load_bill(invoice, slug, window, cx);
    }

    fn load_bill(
        &mut self,
        invoice: InputInvoice,
        slug: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let bill = Bill {
                invoice,
                form: 0,
                title: "Прогноз на месяц".into(),
                about: "Погода на 30 дней вперёд без рекламы".into(),
                seller: "Погодный бот".into(),
                parts: vec![
                    ("Прогноз".into(), price(29900, "RUB")),
                    ("Скидка".into(), price(-5000, "RUB")),
                ],
                total: price(24900, "RUB"),
                stars: false,
                pages: vec![("Банковская карта".into(), "https://example.com/".into())],
                page: 0,
                card: Some(("Карта из примера *4242".into(), "{}".into())),
                notes: vec!["Это пример, ничего не спишется".into()],
                slug,
                since: Instant::now(),
            };
            self.show_bill(bill, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let form = functions::get_payment_form(invoice.clone(), Some(theme()), client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let made = match form {
                    Ok(enums::PaymentForm::PaymentForm(form)) => {
                        let seller = this.chat_name(form.seller_bot_user_id);
                        bill(form, invoice, seller, slug.clone())
                    }
                    Err(error) => Err(format!("Счёт не открылся: {}", error.message)),
                };
                match made {
                    Ok(bill) => this.show_bill(bill, window, cx),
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

    fn show_bill(&mut self, mut bill: Bill, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing is paid behind the passcode, and the app may be gone.
        let waits = self.bill_waits(&bill);
        if crate::app::lock::on() || bill.slug.is_some() && bill.card.is_none() && waits.is_none() {
            if waits.is_some() {
                self.web_pending = None;
                self.tell_app(&bill.slug, "cancelled");
            }
            return;
        }
        if waits.is_some() {
            self.come_forward(window, cx);
            self.web_pending = waits;
        }
        bill.since = Instant::now();
        self.ask(Dialog::Pay(Box::new(bill)), window, cx);
    }

    /// What the app that wants the money waits for, if it is still open
    fn bill_waits(&self, bill: &Bill) -> Option<Pending> {
        let (serial, slug) = bill.slug.clone()?;
        self.app_is(serial).then_some(Pending::Invoice(slug))
    }

    fn tell_app(&self, slug: &Option<(u64, String)>, status: &str) {
        if let Some((serial, slug)) = slug {
            self.answer_late(*serial, "invoice_closed", json!({ "slug": slug, "status": status }));
        }
    }

    /// The main button of the box: first for the card, then for paying.
    pub fn pay(&mut self, mut bill: Bill, window: &mut Window, cx: &mut Context<Self>) {
        // A page decides when the box comes. It could make the user click where
        // the button is going to be, so the first moment does not count.
        if bill.since.elapsed() < super::panel::GRACE {
            bill.since = Instant::now();
            return self.show_bill(bill, window, cx);
        }
        let credentials = match (&bill.card, bill.stars) {
            (_, true) => None,
            (Some((_, data)), _) => Some(InputCredentials::New(types::InputCredentialsNew {
                data: data.clone(),
                allow_save: false,
            })),
            (None, false) => {
                let Some((_, url)) = bill.pages.get(bill.page).cloned() else { return };
                self.web_pending = self.bill_waits(&bill);
                self.bill = Some(bill);
                let page = Page::Url(url);
                self.show_page(Kind::Card, "Оплата".into(), page, None, 0, window, cx);
                return;
            }
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user("Это пример, ничего не оплачено".into(), cx);
            self.tell_app(&bill.slug, "paid");
            return;
        };
        self.notify_user("Оплачиваю...".into(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let paid = functions::send_payment_form(
                bill.invoice.clone(),
                bill.form,
                String::new(),
                String::new(),
                credentials,
                0,
                client,
            )
            .await;
            let _ = this.update_in(cx, |this, window, cx| match paid {
                Ok(enums::PaymentResult::PaymentResult(paid)) if paid.success => {
                    this.notify_user(format!("Оплачено: {}", bill.total), cx);
                    this.tell_app(&bill.slug, "paid");
                }
                Ok(enums::PaymentResult::PaymentResult(paid)) => {
                    let page = Page::Url(paid.verification_url);
                    this.notify_user("Банк просит подтвердить оплату".into(), cx);
                    this.show_page(Kind::Check, "Подтверждение".into(), page, None, 0, window, cx);
                    this.tell_app(&bill.slug, "pending");
                }
                Err(error) => {
                    let text = match error.message.as_str() {
                        "BALANCE_TOO_LOW" => "Не хватает звёзд на балансе".to_string(),
                        message => format!("Оплата не прошла: {message}"),
                    };
                    this.notify_user(text, cx);
                    this.tell_app(&bill.slug, "failed");
                }
            });
        })
        .detach();
    }

    /// The provider's page has taken a card. Nothing is paid yet.
    pub fn on_card(
        &mut self,
        title: String,
        data: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_web(Kind::Card, cx);
        if let Some(mut bill) = self.bill.take() {
            let title = if title.is_empty() { "Карта указана".into() } else { title };
            bill.card = Some((title, data));
            if !crate::app::hidden::on() {
                window.activate_window();
            }
            self.show_bill(bill, window, cx);
        }
    }

    pub fn pay_box(&self, bill: &Bill, cx: &mut Context<Self>) -> Div {
        let row = |name: String, value: String| {
            div()
                .mt(px(6.))
                .flex()
                .justify_between()
                .gap(px(12.))
                .child(div().min_w_0().truncate().child(name))
                .child(div().flex_none().child(value))
        };
        let pages = (bill.card.is_none() && bill.pages.len() > 1).then(|| {
            div().mt(px(12.)).flex().flex_col().gap(px(4.)).children(
                bill.pages.iter().enumerate().map(|(i, (name, _))| {
                    div()
                        .id(("pay-page", i))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(if i == bill.page { c("lightButtonBgOver") } else { c("windowBgOver") })
                        .child(name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Dialog::Pay(bill)) = &mut this.dialog {
                                bill.page = i;
                            }
                            cx.notify();
                        }))
                }),
            )
        });
        let muted = |text: SharedString| div().mt(px(8.)).text_color(c("windowSubTextFg")).child(text);
        div()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(bill.title.clone()))
            .when(!bill.about.is_empty(), |el| {
                let about = muted(bill.about.clone().into());
                let about = about.id("pay-about").max_h(px(100.)).overflow_y_scroll();
                el.child(kit::scroll::scrolled("pay-about-scroll", about, |bar| bar.solid().edges()))
            })
            .when(bill.parts.len() > 1, |el| {
                let rows = bill.parts.iter().map(|(name, value)| row(name.clone(), value.clone()));
                el.child(div().mt(px(8.)).children(rows))
            })
            .child(
                row("Итого".into(), bill.total.clone())
                    .mt(px(12.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(row("Кому".into(), bill.seller.clone()))
            .children(bill.card.as_ref().map(|(card, _)| row("Чем".into(), card.clone())))
            .children(pages)
            .children(bill.notes.iter().map(|note| muted(note.clone().into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    fn form(kind: PaymentFormType) -> types::PaymentForm {
        let description = types::FormattedText { text: "about".into(), entities: Vec::new() };
        types::PaymentForm {
            id: 1,
            r#type: kind,
            seller_bot_user_id: 2,
            product_info: types::ProductInfo { title: "thing".into(), description, photo: None },
        }
    }

    fn regular(url: &str, amounts: &[i64], address: bool) -> PaymentFormType {
        let part = |amount: &i64| types::LabeledPricePart { label: "part".into(), amount: *amount };
        PaymentFormType::Regular(types::PaymentFormTypeRegular {
            invoice: types::Invoice {
                currency: "RUB".into(),
                price_parts: amounts.iter().map(part).collect(),
                subscription_period: 0,
                max_tip_amount: 0,
                suggested_tip_amounts: Vec::new(),
                recurring_payment_terms_of_service_url: String::new(),
                terms_of_service_url: String::new(),
                is_test: false,
                need_name: false,
                need_phone_number: false,
                need_email_address: false,
                need_shipping_address: address,
                send_phone_number_to_provider: false,
                send_email_address_to_provider: false,
                is_flexible: false,
            },
            payment_provider_user_id: 3,
            payment_provider: PaymentProvider::Other(types::PaymentProviderOther { url: url.into() }),
            additional_payment_options: Vec::new(),
            saved_order_info: None,
            saved_credentials: Vec::new(),
            can_save_credentials: false,
            need_password: false,
        })
    }

    #[test]
    fn bills_are_clear_or_refused() {
        let invoice = || InputInvoice::Name(types::InputInvoiceName { name: "a".into() });
        let made = |kind| bill(form(kind), invoice(), "bot".into(), None);
        let stars = made(PaymentFormType::Stars(types::PaymentFormTypeStars { star_count: 50 }));
        let stars = stars.ok().unwrap();
        assert!(stars.stars && stars.total.starts_with("50") && stars.action() == "Заплатить");
        let card = made(regular("https://pay.example/", &[29900, -5000], false)).ok().unwrap();
        assert_eq!(card.total.replace('\u{a0}', " "), "249 ₽");
        assert_eq!(card.action(), "Указать карту");
        // Unsafe pages, missing addresses and strange sums
        assert!(made(regular("http://pay.example/", &[100], false)).is_err());
        assert!(made(regular("https://pay.example/", &[100], true)).is_err());
        assert!(made(regular("https://pay.example/", &[i64::MAX, 1], false)).is_err());
        assert!(made(regular("https://pay.example/", &[100, -100], false)).is_err());
    }
}
