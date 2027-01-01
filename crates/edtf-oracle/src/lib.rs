// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A reference reader of EDTF, which is ISO 8601-2:2019 Annex A.
//!
//! It answers one question about a text: whether it is EDTF, and at what
//! level. It is written from ISO 8601-1:2019 and ISO 8601-2:2019 alone, and
//! from the D-decisions of `docs/spec-notes.md` where both are silent. The
//! crate has no dependency, so it cannot call the parser it judges.
//!
//! - [`grammar`] is the standard as data: one rule for each clause, with its
//!   ground and its level.
//! - [`read`] reads a text by that grammar, and [`write()`] writes one from
//!   it, so the two cannot drift.
//! - [`compare`] holds what a parser answered to what the reader answers.

#![no_std]

extern crate alloc;

mod calendar;
mod compare;
mod form;
pub mod grammar;

pub use compare::{Accepted, Observation, check, compare};
pub use form::{Condition, Form, Ground, Reading, Rule, Use, characters, read, rules, write};
