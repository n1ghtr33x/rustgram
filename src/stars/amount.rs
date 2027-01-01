//! Sums of stars and toncoins. Telegram counts both down to a billionth, so
//! they are whole numbers here from the first to the last step.

use tdlib_rs::types::StarAmount;

/// How many of the smallest parts make one star or one toncoin
const UNIT: i128 = 1_000_000_000;

/// CreditsAmount
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount(i128);

impl From<&StarAmount> for Amount {
    fn from(amount: &StarAmount) -> Self {
        Self(i128::from(amount.star_count) * UNIT + i128::from(amount.nanostar_count))
    }
}

impl std::ops::Add for Amount {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl std::ops::Sub for Amount {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self(self.0 - other.0)
    }
}

impl std::ops::Neg for Amount {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Amount {
    pub fn whole(count: i64) -> Self {
        Self(i128::from(count) * UNIT)
    }

    /// Toncoins as TDLib counts them
    pub fn nanos(count: i64) -> Self {
        Self(count.into())
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub fn is_out(self) -> bool {
        self.0 < 0
    }

    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    /// The whole ones in it, without what is over
    pub fn floor(self) -> i64 {
        self.0.div_euclid(UNIT).clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }

    /// How many whole stars have to be bought to have `price`, or zero
    pub fn lacks(self, price: i64) -> i64 {
        let missing = i128::from(price) * UNIT - self.0;
        if missing <= 0 { 0 } else { ((missing + UNIT - 1) / UNIT).min(i64::MAX.into()) as i64 }
    }

    /// The number as it is written: FormatCreditsAmountDecimal
    pub fn text(self) -> String {
        let (whole, rest) = (self.0.unsigned_abs() / UNIT as u128, self.0.unsigned_abs() % UNIT as u128);
        let mut text = if self.0 < 0 { "\u{2212}".to_string() } else { String::new() };
        text += &grouped(whole);
        if rest > 0 {
            text += &format!(",{rest:09}");
            text.truncate(text.trim_end_matches('0').len());
        }
        text
    }

    /// What it is worth in cents, at so many billionths of a dollar for one
    pub fn cents(self, rate: i64) -> i64 {
        let whole = self.0 * i128::from(rate);
        // Billionths of billionths of a dollar, to the nearest cent
        let cent = UNIT * UNIT / 100;
        ((whole + whole.signum() * cent / 2) / cent).clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }
}

/// Telegram tells the rate as a fraction. It becomes a whole number of
/// billionths of a dollar at once, and nothing is counted with fractions.
pub fn rate(usd: f64) -> i64 {
    if usd.is_finite() && usd > 0. { (usd * 1e9).round() as i64 } else { 0 }
}

/// `price * count`, or nothing when it is not a sum that can be asked for
pub fn total(price: i64, count: usize) -> Option<i64> {
    price.checked_mul(count.try_into().ok()?).filter(|sum| *sum >= 0)
}

/// A number in groups of three digits
pub fn grouped(number: u128) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}

/// What the user has typed as a number of stars
pub fn typed(text: &str) -> Option<i64> {
    let digits: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    (!digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stars(star_count: i64, nanostar_count: i32) -> Amount {
        (&StarAmount { star_count, nanostar_count }).into()
    }

    #[test]
    fn sums_are_exact_and_written_as_they_are() {
        let text = |amount: Amount| amount.text().replace('\u{a0}', " ");
        // Tenths that a fraction of the machine cannot hold
        let tenth = stars(0, 100_000_000);
        assert_eq!(text(tenth + tenth + tenth), "0,3");
        assert_eq!(text(stars(1_234_567, 890_000_000)), "1 234 567,89");
        assert_eq!(text(stars(0, 1)), "0,000000001");
        // Telegram gives both parts of what was spent with the sign.
        assert_eq!(text(stars(-12, -500_000_000)), "\u{2212}12,5");
        assert_eq!(text(stars(3, 0) - stars(3, 250_000_000)), "\u{2212}0,25");
        assert_eq!(stars(-12, -500_000_000).abs().text(), "12,5");
        assert_eq!(text(Amount::nanos(i64::MAX) + Amount::nanos(1)), "9 223 372 036,854775808");
        assert_eq!(text(Amount::whole(i64::MAX)), "9 223 372 036 854 775 807");
    }

    #[test]
    fn what_is_missing_is_rounded_up_and_what_is_there_down() {
        assert_eq!(stars(49, 999_999_999).lacks(50), 1);
        assert_eq!(stars(50, 0).lacks(50), 0);
        assert_eq!(stars(51, 0).lacks(50), 0);
        assert_eq!(stars(0, 0).lacks(50), 50);
        assert_eq!(stars(49, 999_999_999).floor(), 49);
        assert_eq!(stars(0, -1).floor(), -1);
    }

    #[test]
    fn dollars_are_rounded_to_a_cent() {
        let rate = rate(0.013);
        assert_eq!(rate, 13_000_000);
        assert_eq!(stars(1, 0).cents(rate), 1);
        assert_eq!(stars(1000, 0).cents(rate), 1300);
        // Half a cent is one, and to the other side as well.
        assert_eq!(stars(0, 500_000_000).cents(10_000_000), 1);
        assert_eq!(stars(0, -500_000_000).cents(10_000_000), -1);
        assert_eq!(super::rate(f64::NAN), 0);
        assert_eq!(super::rate(-1.), 0);
    }

    #[test]
    fn sums_that_cannot_be_are_refused() {
        assert_eq!(total(5, 3), Some(15));
        assert_eq!(total(i64::MAX, 2), None);
        assert_eq!(total(-1, 2), None);
        assert_eq!(typed("1 000"), Some(1000));
        assert_eq!((typed(""), typed("-5"), typed("1,5"), typed("99999999999999999999")), (None, None, None, None));
    }
}
