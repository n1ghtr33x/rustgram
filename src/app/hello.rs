//! Windows Hello in the place of the passcode: a face, a finger or the PIN of
//! Windows. The passcode stays, and it is asked for first after every start.

use crate::kit::lang::t;
use windows::{
    Security::Credentials::UI::{UserConsentVerificationResult as Said, UserConsentVerifier, UserConsentVerifierAvailability},
    Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
    core::{HSTRING, Result, factory},
};

/// What came of asking
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Yes,
    /// The user has closed the question: nothing is said about that.
    No,
    /// Too many tries
    Flood,
    /// It cannot be asked now
    Failed,
}

impl Answer {
    /// system_unlock_win.cpp
    fn of(said: Said) -> Self {
        match said {
            Said::Verified => Self::Yes,
            Said::Canceled => Self::No,
            Said::RetriesExhausted | Said::DeviceBusy => Self::Flood,
            _ => Self::Failed,
        }
    }

    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Yes | Self::No => None,
            Self::Flood => Some(t("lng_flood_error")),
            Self::Failed => Some(t("own_windows_hello_is_not")),
        }
    }
}

/// Whether Windows can ask at all. This shows nothing.
pub async fn there() -> bool {
    let ask = async || UserConsentVerifier::CheckAvailabilityAsync()?.await;
    ask().await == Ok(UserConsentVerifierAvailability::Available)
}

/// The name of what a call gives, without the crate that it is from: the
/// second one says the same as the first.
fn alike<T>(_: fn(&HSTRING) -> Result<T>, second: Result<T>) -> Result<T> {
    second
}

/// Shows the question of Windows over a window.
pub async fn ask(window: isize) -> Answer {
    let ask = async || {
        let words = HSTRING::from(t("lng_passcode_winhello_unlock"));
        let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: Windows looks whether the handle is that of a window, and
        // nothing here is used after the call but its answer.
        let asked = unsafe { verifier.RequestVerificationForWindowAsync(HWND(window as *mut _), &words) };
        alike(UserConsentVerifier::RequestVerificationAsync, asked)?.await
    };
    ask().await.map_or(Answer::Failed, Answer::of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_opens() {
        for said in 0..10 {
            assert_eq!(Answer::of(Said(said)) == Answer::Yes, said == 0, "{said}");
        }
        assert_eq!(Answer::of(Said::Canceled).words(), None);
        assert!(Answer::of(Said::NotConfiguredForUser).words().is_some());
    }
}
