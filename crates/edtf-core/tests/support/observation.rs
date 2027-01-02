// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `edtf-core` answers for a text, in the form the reference reader's
//! check takes (`edtf_oracle::compare`).
//!
//! `tests/iso.rs` and the `roundtrip` fuzz target each include this module,
//! so both compare through one [`observe`].

use edtf_core::{Edtf, level};
use edtf_oracle::{Accepted, Observation};

/// What `edtf-core` answers for `text`.
#[must_use = "an observation asserts nothing until `edtf_oracle::compare` is given it"]
pub fn observe(text: &str) -> Observation<'_> {
    Observation {
        text,
        parsed: Edtf::parse(text)
            .ok()
            .zip(level(text))
            .map(|(value, level)| Accepted {
                level,
                canonical: value.to_string(),
                value_level: value.level(),
            }),
    }
}
