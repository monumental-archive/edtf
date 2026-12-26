// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! This workspace's checks that no test can make. Nothing here is
//! published.
//!
//! [`speed`] is the logic of `compare-speed`, the program behind
//! `mise run audit:speed`.

extern crate alloc;

pub mod speed;
