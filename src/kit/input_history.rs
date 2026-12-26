//! The steps a text field can take back and make again. Typing is joined
//! into steps as in Telegram Desktop: letters go on with the letters before
//! them, while a space, a new line and every deletion start a step.

use crate::telegram::written::Written;

/// How a change joins the steps before it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    /// Letters typed at the cursor: they go on with the typing that ended there.
    Typed,
    /// Typing that starts a step, as a space does; what is typed next joins it.
    Opening,
    /// A step of its own
    Alone,
}

struct Entry {
    /// The text on the other side of the step
    text: Written,
    /// Where the cursor stands after the step is taken back, and after it is
    /// made again
    back: usize,
    forth: usize,
    /// Where typing may go on within the step
    typing: Option<usize>,
}

// ponytail: every step keeps the whole text; keep only the changed part if
// fields ever hold megabytes.
#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl History {
    /// Takes note of a change that is about to be made at `at`. `before`
    /// gives the text as it still is; the cursor stands at `back` now and
    /// will stand at `forth`.
    pub fn record(
        &mut self,
        before: impl FnOnce() -> Written,
        back: usize,
        at: usize,
        forth: usize,
        step: Step,
    ) {
        self.redo.clear();
        let typing = (step != Step::Alone).then_some(forth);
        if step == Step::Typed
            && let Some(last) = self.undo.last_mut()
            && last.typing == Some(at)
        {
            (last.forth, last.typing) = (forth, typing);
            return;
        }
        self.undo.push(Entry { text: before(), back, forth, typing });
    }

    /// The text before the last step and where the cursor goes. `now` is kept
    /// for making the step again.
    pub fn undo(&mut self, now: &Written) -> Option<(Written, usize)> {
        let Entry { text, back, forth, .. } = self.undo.pop()?;
        self.redo.push(Entry { text: now.clone(), back, forth, typing: None });
        Some((text, back))
    }

    pub fn redo(&mut self, now: &Written) -> Option<(Written, usize)> {
        let Entry { text, back, forth, .. } = self.redo.pop()?;
        self.undo.push(Entry { text: now.clone(), back, forth, typing: None });
        Some((text, forth))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field that only knows how to type, to delete and to go back.
    #[derive(Default)]
    struct Field {
        text: String,
        cursor: usize,
        history: History,
    }

    impl Field {
        fn put(&mut self, at: usize, gone: usize, new: &str, step: Step) {
            let (before, back) = (Written::from(self.text.clone()), self.cursor);
            self.history.record(|| before, back, at, at + new.len(), step);
            self.text.replace_range(at..at + gone, new);
            self.cursor = at + new.len();
        }

        /// Types the way the field does: a space starts a step.
        fn key(&mut self, typed: &str) {
            for letter in typed.chars() {
                let step = if letter == ' ' { Step::Opening } else { Step::Typed };
                self.put(self.cursor, 0, &letter.to_string(), step);
            }
        }

        fn backspace(&mut self) {
            self.put(self.cursor - 1, 1, "", Step::Alone);
        }

        fn undo(&mut self) -> bool {
            let found = self.history.undo(&self.text.clone().into());
            found.map(|(written, cursor)| (self.text, self.cursor) = (written.text, cursor)).is_some()
        }

        fn redo(&mut self) -> bool {
            let found = self.history.redo(&self.text.clone().into());
            found.map(|(written, cursor)| (self.text, self.cursor) = (written.text, cursor)).is_some()
        }
    }

    #[test]
    fn typing_goes_back_word_by_word() {
        let mut field = Field::default();
        field.key("привет мир снова");
        assert!(field.undo());
        assert_eq!((field.text.as_str(), field.cursor), ("привет мир", "привет мир".len()));
        assert!(field.undo());
        assert_eq!(field.text, "привет");
        assert!(field.undo());
        assert_eq!((field.text.as_str(), field.cursor), ("", 0));
        assert!(!field.undo());
        assert!(field.redo() && field.redo());
        assert_eq!((field.text.as_str(), field.cursor), ("привет мир", "привет мир".len()));
        assert!(field.redo());
        assert_eq!(field.text, "привет мир снова");
        assert!(!field.redo());
    }

    #[test]
    fn every_deletion_is_a_step() {
        let mut field = Field::default();
        field.key("abc");
        field.backspace();
        field.backspace();
        field.key("xy");
        assert_eq!(field.text, "axy");
        // The letters after a deletion are a step of their own.
        assert!(field.undo());
        assert_eq!((field.text.as_str(), field.cursor), ("a", 1));
        assert!(field.undo());
        assert_eq!((field.text.as_str(), field.cursor), ("ab", 2));
        assert!(field.undo());
        assert_eq!(field.text, "abc");
        assert!(field.undo());
        assert_eq!(field.text, "");
    }

    #[test]
    fn typing_elsewhere_starts_a_step() {
        let mut field = Field::default();
        field.key("ac");
        field.cursor = 1;
        field.key("b");
        assert_eq!(field.text, "abc");
        assert!(field.undo());
        assert_eq!((field.text.as_str(), field.cursor), ("ac", 1));
        // Back at the end the typing goes on, as in Qt.
        field.cursor = 2;
        field.key("d");
        assert!(field.undo());
        assert_eq!(field.text, "");
    }

    #[test]
    fn a_new_change_forgets_what_was_taken_back() {
        let mut field = Field::default();
        field.key("one two");
        assert!(field.undo());
        field.key("!");
        assert!(!field.redo());
        assert_eq!(field.text, "one!");
        // The mark joined the word it was typed after.
        assert!(field.undo());
        assert_eq!(field.text, "");
        field.history.clear();
        assert!(!field.history.can_undo() && !field.history.can_redo());
    }
}
