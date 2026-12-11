//! How a piece turns a signed measurement into a vote.

/// Shortest and longest time one reading of a piece may stay usable.
pub(crate) const VALID_FOR_FLOOR_US: u64 = 100_000;
pub(crate) const VALID_FOR_CEILING_US: u64 = 86_400_000_000;

/// Threshold, saturation and validity window of one piece, in the unit of
/// that piece's measurement and in microseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoteScale {
    pub(crate) threshold: f64,
    pub(crate) saturation: f64,
    pub(crate) valid_for_us: u64,
}

impl VoteScale {
    /// Smallest magnitude that votes.
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }
    /// Magnitude at which the vote reaches full strength.
    pub const fn saturation(&self) -> f64 {
        self.saturation
    }
    /// How long one reading stays usable, in microseconds.
    pub const fn valid_for_us(&self) -> u64 {
        self.valid_for_us
    }
    /// The first of the three keys outside its bounds, as an index.
    pub(crate) fn invalid_part(&self, ceiling: f64) -> Option<usize> {
        let threshold = self.threshold.is_finite() && self.threshold > 0.0;
        let saturation = self.saturation.is_finite()
            && self.saturation >= self.threshold
            && self.saturation <= ceiling;
        let valid_for = (VALID_FOR_FLOOR_US..=VALID_FOR_CEILING_US).contains(&self.valid_for_us);
        [threshold, saturation, valid_for]
            .iter()
            .position(|valid| !valid)
    }
}

/// Declares the settings section of one piece: the vote scale keys plus any
/// extra key of the piece, each with the closed range it must stay in.
/// `ceiling` bounds threshold and saturation.
macro_rules! piece_section {
    ($(#[$meta:meta])* $name:ident, $prefix:literal, ceiling $ceiling:expr, {
        threshold = $threshold:expr, saturation = $saturation:expr, valid_for_us = $valid:expr
        $(, $(#[$field_meta:meta])* $field:ident: $kind:ty = $default:expr => $range:expr)* $(,)?
    }) => {
        section! {
            $(#[$meta])*
            $name, $prefix {
                /// Smallest magnitude that votes.
                threshold: f64 = $threshold,
                /// Magnitude at which the vote reaches full strength.
                saturation: f64 = $saturation,
                /// How long one reading stays usable.
                valid_for_us: u64 = $valid,
                $($(#[$field_meta])* $field: $kind = $default,)*
            }
        }
        impl $name {
            /// The vote scale of this piece.
            pub fn scale(&self) -> $crate::VoteScale {
                $crate::VoteScale {
                    threshold: self.threshold,
                    saturation: self.saturation,
                    valid_for_us: self.valid_for_us,
                }
            }
            /// The first vote-scale key outside its bounds.
            pub(crate) fn invalid_scale_key(&self) -> Option<&'static str> {
                const KEYS: [&str; 3] = [
                    concat!($prefix, ".threshold"),
                    concat!($prefix, ".saturation"),
                    concat!($prefix, ".valid_for_us"),
                ];
                self.scale().invalid_part($ceiling).map(|part| KEYS[part])
            }
            /// The first extra key outside its range.
            pub(crate) fn invalid_extra_key(&self) -> Option<&'static str> {
                $(if !($range).contains(&self.$field) {
                    return Some(concat!($prefix, ".", stringify!($field)));
                })*
                None
            }
        }
    };
}

/// Declares a section whose every key has the closed range it must stay
/// in and no vote scale: the settings of an unsigned gauge.
macro_rules! bounded_section {
    ($(#[$meta:meta])* $name:ident, $prefix:literal, {
        $($(#[$field_meta:meta])* $field:ident: $kind:ty = $default:expr => $range:expr),* $(,)?
    }) => {
        section! {
            $(#[$meta])*
            $name, $prefix {
                $($(#[$field_meta])* $field: $kind = $default,)*
            }
        }
        impl $name {
            pub(crate) fn invalid_scale_key(&self) -> Option<&'static str> {
                None
            }
            /// The first key outside its range.
            pub(crate) fn invalid_extra_key(&self) -> Option<&'static str> {
                $(if !($range).contains(&self.$field) {
                    return Some(concat!($prefix, ".", stringify!($field)));
                })*
                None
            }
        }
    };
}

/// Declares the group of every piece section with its text routing.
macro_rules! piece_settings {
    ($($field:ident: $section:ident,)*) => {
        /// Settings of every directional piece and gauge.
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct PieceSettings {
            $(pub $field: $section,)*
        }
        impl PieceSettings {
            /// `Some(parsed)` when `prefix` names a piece section.
            pub(crate) fn set(&mut self, prefix: &str, field: &str, value: &str) -> Option<bool> {
                $(if prefix == self.$field.prefix() {
                    return self.$field.set(field, value);
                })*
                None
            }
            pub(crate) fn render(&self, lines: &mut Vec<String>) {
                $(self.$field.render(lines);)*
            }
            /// The first key of any piece outside its bounds.
            pub(crate) fn invalid_key(&self) -> Option<&'static str> {
                None$(.or_else(|| self.$field.invalid_scale_key())
                    .or_else(|| self.$field.invalid_extra_key()))*
            }
        }
    };
}
