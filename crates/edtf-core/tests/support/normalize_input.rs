// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The input of the `normalize` fuzz target: the options the normaliser
//! takes, and a text.
//!
//! Its bytes are the form of a file of `fuzz/corpus/normalize/`: one byte for
//! the language, one for the numeric order and one for the default century,
//! each the place of the value in its list in `normalize_options`, then the
//! text in UTF-8. The fuzz target reads that form and the corpus writer
//! (`tests/fuzz_corpus.rs`) writes it, both from this module. The including
//! module declares `normalize_options` beside this one and has `arbitrary` in
//! scope: the target takes it from `libfuzzer_sys`.

use core::str::from_utf8;

use super::{
    arbitrary::{Arbitrary, Error, Result, Unstructured},
    normalize_options::{LANGUAGES, NUMERIC_ORDERS, centuries},
};

/// A text, and the options it is read under, as the wasm binding and the
/// outputs record name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Input<'text> {
    /// The language's tag.
    pub language: &'text str,
    /// The name of the numeric order, if the caller gives one.
    pub numeric_order: Option<&'text str>,
    /// The first year of the default century, if the caller gives one.
    pub default_century: Option<u16>,
    /// The text.
    pub text: &'text str,
}

impl Input<'_> {
    /// The bytes that read as this input; `None` when it names a language, an
    /// order or a century that is not in its list.
    #[must_use = "this only makes the bytes: no corpus file is written here"]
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
