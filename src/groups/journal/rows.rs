//! The rows of the log: InnerWidget::rebuildDisplayItems.

use super::*;
use crate::telegram::model::{Button, ButtonLook, attached, day, day_label};

/// Messages that one admin deletes within so many seconds make a pack:
/// kDeleteGroupTimeWindowSeconds.
const TOGETHER: i64 = 5;
/// Up to so many are shown as they are.
const FEW: usize = 3;
/// kMaxNames
const NAMES: usize = 4;

/// How many of the deeds, from the newest, belong together
pub fn pack(deeds: &[Deed]) -> usize {
    let Some(first) = deeds.first() else { return 0 };
    let together = |deed: &&Deed| {
        deed.gone.is_some() && deed.who == first.who && (first.date - deed.date).abs() <= TOGETHER
    };
    deeds.iter().take_while(together).count().max(1)
}

/// The words over a pack, which fold and unfold it: createGroupSummaryItem
fn summary(pack: &[Deed], open: bool, name: &dyn Fn(i64) -> String) -> Message {
    let (first, last) = (&pack[0], &pack[pack.len() - 1]);
    let mut authors: Vec<&str> = Vec::new();
    for message in pack.iter().filter_map(|deed| deed.shown.last()) {
        if !authors.contains(&message.sender.as_str()) {
            authors.push(&message.sender);
        }
    }
    let mut names = authors[..authors.len().min(NAMES)].join(", ");
    if authors.len() > NAMES {
        names += ", …";
    }
    let link = t(if open { "lng_admin_log_hide_all" } else { "lng_admin_log_show_all" });
    let link = deeds::linked(link.into(), Link::Hidden(format!("{PACK}{}", first.id)));
    let from = deeds::linked(name(first.who), Link::User(first.who));
    let words = tn("lng_admin_log_deleted_messages_collapsed", pack.len() as i64, &[]);
    let words = deeds::fill(&words, &[("from", from), ("names", names.into()), ("link", link)]);
    Message {
        // Far from the numbers of all other messages here
        id: last.shown[0].id - (1 << 40),
        date: last.date,
        sender_id: last.who,
        text: words.text,
        entities: words.entities,
        service: Some(0),
        ..Message::default()
    }
}

/// The deeds are told of from the oldest. `packed` is whether many deleted
/// messages are folded together, unless they are in `open`.
pub fn rows_of(deeds: &[Deed], open: &[i64], packed: bool, name: &dyn Fn(i64) -> String) -> Vec<Row> {
    let mut messages = Vec::new();
    let mut rest = deeds;
    // From below
    while !rest.is_empty() {
        let (part, older) = rest.split_at(pack(rest));
        rest = older;
        let folded = packed && part.len() > FEW;
        let unfolded = part.iter().any(|deed| open.contains(&deed.id));
        if folded && !unfolded {
            let oldest = &part[part.len() - 1];
            let mut message = oldest.shown[oldest.shown.len() - 1].clone();
            let text = tn("lng_admin_log_expand_more", part.len() as i64 - 1, &[]);
            let press = Press::Callback(format!("{PACK}{}", part[0].id));
            message.buttons = vec![vec![Button { text, look: ButtonLook::Usual, press }]];
            messages.push(message);
        } else {
            messages.extend(part.iter().flat_map(|deed| deed.shown.iter().rev()).cloned());
        }
        if folded {
            messages.push(summary(part, unfolded, name));
        }
    }
    let mut rows = Vec::new();
    let mut messages = messages.into_iter().rev().peekable();
    let mut before: Option<Message> = None;
    while let Some(message) = messages.next() {
        if before.as_ref().is_none_or(|before| day(before.date) != day(message.date)) {
            rows.push(Row::Day(day_label(message.date)));
        }
        let first = !before.is_some_and(|before| attached(&before, &message));
        let last = !messages.peek().is_some_and(|after| attached(&message, after));
        before = Some(message.clone());
        rows.push(Row::Message { message, first, last, read: true, face: None, album: Vec::new() });
    }
    rows
}

/// How many rows stay as they are, from above and from below
pub fn stay(old: &[Row], new: &[Row]) -> (usize, usize) {
    let same = |(old, new): &(&Row, &Row)| match (old, new) {
        (Row::Day(old), Row::Day(new)) => old == new,
        (Row::Message { message: old, first, last, .. }, Row::Message { message: new, first: head, last: foot, .. }) => {
            old.id == new.id && (first, last) == (head, foot) && old.text == new.text && old.buttons.len() == new.buttons.len()
        }
        _ => false,
    };
    let above = old.iter().zip(new).take_while(same).count();
    let below = old[above..].iter().rev().zip(new[above..].iter().rev()).take_while(same).count();
    (above, below)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deed(id: i64, date: i64, who: i64, author: &str) -> Deed {
        let message = |id: i64, sender: &str| Message { id, date, sender: sender.into(), sender_id: -id, ..Default::default() };
        let line = Message { service: Some(0), ..message(-2 * id, "") };
        Deed { id, date, who, gone: Some((id, false)), shown: vec![line, message(-2 * id - 1, author)] }
    }

    fn numbers(rows: &[Row]) -> Vec<i64> {
        let number = |row: &Row| match row {
            Row::Message { message, .. } => Some(message.id),
            _ => None,
        };
        rows.iter().filter_map(number).collect()
    }

    #[test]
    fn many_deleted_messages_are_folded() {
        let now = 1_700_000_000;
        let name = |_: i64| "Аня".to_string();
        let mut deeds: Vec<_> = (0..5).map(|i| deed(20 - i, now - i, 7, ["Боб", "Ева"][i as usize % 2])).collect();
        deeds.push(deed(15, now - 6, 7, "Боб"));
        assert_eq!((pack(&deeds), pack(&deeds[5..]), pack(&[])), (5, 1, 0));
        let rows = rows_of(&deeds, &[], true, &name);
        // The older one, the words over the pack, and the oldest message in it
        assert_eq!(numbers(&rows), [-30, -31, -32 - (1 << 40), -33]);
        let Row::Message { message, .. } = &rows[3] else { panic!() };
        assert_eq!(message.text, "Аня удалил(а) 5 сообщений от Боб, Ева (Показать все).");
        // Any of its deeds keeps a pack unfolded, and a search folds none.
        assert_eq!(numbers(&rows_of(&deeds, &[18], true, &name)).len(), 13);
        assert_eq!(numbers(&rows_of(&deeds, &[], false, &name)).len(), 12);
        // Three are not many.
        deeds.drain(..3);
        assert_eq!((pack(&deeds), numbers(&rows_of(&deeds, &[], true, &name)).len()), (3, 6));
    }

    #[test]
    fn what_does_not_change_stays() {
        let name = |_: i64| String::new();
        let now = 1_700_000_000;
        let all: Vec<_> = (0..4).map(|i| deed(9 - i, now - 100 * i, 7, "Боб")).collect();
        let (old, new) = (rows_of(&all[1..3], &[], true, &name), rows_of(&all, &[], true, &name));
        // A day and two older rows have come from above, and two newer ones from below.
        assert_eq!((old.len(), new.len()), (5, 9));
        assert_eq!(stay(&old, &old), (5, 0));
        assert_eq!(stay(&old, &new), (1, 0));
        assert_eq!(stay(&rows_of(&all[1..], &[], true, &name), &new), (7, 0));
        assert_eq!(stay(&rows_of(&all[..3], &[], true, &name), &new), (1, 6));
    }
}
