// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A short way to write a Julian date.

use edtf_calendars::JulianDate;

/// The Julian date of these fields, valid or not.
pub(crate) const fn j(year: i64, month: u8, day: u8) -> JulianDate {
    JulianDate { year, month, day }
}
