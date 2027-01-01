// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The input of the `normalize` fuzz target: the options the normaliser
//! takes, and a text.
//!
//! Its bytes are the form of a file of `fuzz/corpus/normalize/`: one byte for
//! the language, one for the numeric order and one for the default century,
//! each the place of the value in the list of what the option takes, then the
//! text in UTF-8. The fuzz target reads that form and the corpus writer
//! (`tests/fuzz_corpus.rs`) writes it, both from this module. The including
//! crate has `arbitrary` in scope at its root: the target takes it from
//! `libfuzzer_sys`.

use core::str::from_utf8;

use super::arbitrary::{Arbitrary, Error, Result, Unstructured};

/// The language a text is read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Language {
    /// English.
    English,
    /// Russian.
    Russian,
}

/// The order of an all-numeric date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NumericOrder {
    /// The day, then the month.
    DayFirst,
    /// The month, then the day.
    MonthFirst,
}

/// Every language.
pub const LANGUAGES: [Language; 2] = [Language::English, Language::Russian];

/// No numeric order, and each one.
pub const NUMERIC_ORDERS: [Option<NumericOrder>; 3] = [
    None,
    Some(NumericOrder::DayFirst),
    Some(NumericOrder::MonthFirst),
];

/// No default century, and each one by its first year, 0 to 9900.
pub fn centuries() -> impl ExactSizeIterator<Item = Option<u16>> {
    (0_u16..101).map(|place| place.checked_sub(1)?.checked_mul(100))
}

/// A text, and the options it is read under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Input<'text> {
    /// The language.
    pub language: Language,
    /// The numeric order, if the caller gives one.
    pub numeric_order: Option<NumericOrder>,
    /// The first year of the default century, if the caller gives one.
    pub default_century: Option<u16>,
    /// The text.
    pub text: &'text str,
}

impl Input<'_> {
    /// The bytes that read as this input; `None` when its default century is
    /// not the first year of one.
    #[must_use]
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let places = [
            LANGUAGES.iter().position(|one| *one == self.language)?,
            NUMERIC_ORDERS
                .iter()
                .position(|one| *one == self.numeric_order)?,
            centuries().position(|one| one == self.default_century)?,
        ];
        places
            .into_iter()
            .map(|place| u8::try_from(place).ok())
            .chain(self.text.bytes().map(Some))
            .collect()
    }
}

impl<'text> Arbitrary<'text> for Input<'text> {
    fn arbitrary(u: &mut Unstructured<'text>) -> Result<Self> {
        Ok(Self {
            language: *u.choose(&LANGUAGES)?,
            numeric_order: *u.choose(&NUMERIC_ORDERS)?,
            default_century: u.choose_iter(centuries())?,
            text: from_utf8(u.bytes(u.len())?)
                .ok()
                .ok_or(Error::IncorrectFormat)?,
        })
    }
}
