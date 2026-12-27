//! The words of bspwm for values, in commands as well as in replies and events.

/// A value that has a word.
pub(crate) trait Named: Copy + PartialEq + 'static {
    const NAMES: &'static [(&'static str, Self)];

    fn parse(text: &str) -> Option<Self> {
        let mut names = Self::NAMES.iter();
        names
            .find(|(name, _)| *name == text)
            .map(|&(_, value)| value)
    }

    fn name(self) -> &'static str {
        let mut names = Self::NAMES.iter();
        names
            .find(|(_, value)| *value == self)
            .map_or("", |(name, _)| name)
    }
}

/// Whether a desktop or monitor can have this name. A line break would split a line of
/// the report for bars, and a thousand very long names would not fit in the saved state.
pub(crate) fn is_name(word: &str) -> bool {
    (1..=255).contains(&word.len()) && !word.contains(char::is_control)
}
