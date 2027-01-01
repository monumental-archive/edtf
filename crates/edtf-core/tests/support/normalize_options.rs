// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What each option of the normaliser takes.
//!
//! The names are the wasm binding's and the outputs record's. The
//! `normalize` fuzz target draws from these lists, and a test of
//! `edtf-normalize` holds them to the crate.

/// Every language, by its tag.
pub const LANGUAGES: [&str; 2] = ["en", "ru"];

/// No numeric order, and each one by its name.
pub const NUMERIC_ORDERS: [Option<&str>; 3] = [None, Some("dayFirst"), Some("monthFirst")];

/// No default century, and each one by its first year, 0 to 9900.
pub fn centuries() -> impl ExactSizeIterator<Item = Option<u16>> {
    (0_u16..101).map(|place| place.checked_sub(1)?.checked_mul(100))
}
