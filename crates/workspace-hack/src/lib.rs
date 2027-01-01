// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! No code: what this crate is for is its `Cargo.toml`, which names outside
//! packages with the features the members ask for together. Every member but
//! `edtf-postgres`, which is never built with the rest, has it as a
//! development dependency, so the tests of one member are built on the same
//! packages as the tests of all.
