//! Validation options shared by parsing, validating, and building.

/// Controls how strictly a report is checked and how much is reported back.
///
/// The default is the lenient mode the XARF spec describes: required fields
/// are enforced, recommended fields are not, and unknown fields only warn.
///
/// ```
/// use xarf::Options;
///
/// let options = Options::new().strict(true).show_missing_optional(true);
/// assert!(options.strict);
/// assert_eq!(Options::default(), Options::new());
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Options {
    /// Treat fields marked `x-recommended` in the schema as required, and
    /// report unknown fields as errors instead of warnings.
    pub strict: bool,
    /// List every absent optional or recommended field in the result's
    /// `info`.
    pub show_missing_optional: bool,
}

impl Options {
    /// Lenient defaults. Same as [`Options::default`], usable in `const`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            strict: false,
            show_missing_optional: false,
        }
    }

    /// Set [`Options::strict`].
    #[must_use]
    pub const fn strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }

    /// Set [`Options::show_missing_optional`].
    #[must_use]
    pub const fn show_missing_optional(mut self, show: bool) -> Self {
        self.show_missing_optional = show;
        self
    }
}
