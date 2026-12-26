// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The options the Russian tests normalise under.

use edtf_normalize::{Language, Options};

/// Russian, with every other option at its default.
pub(crate) fn ru() -> Options {
    let mut opts = Options::default();
    opts.language = Language::Russian;
    opts
}
