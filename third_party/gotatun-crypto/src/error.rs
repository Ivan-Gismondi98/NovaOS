// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Errors of the AEAD backend. Added by NOVA OS.

/// The operation failed. The reason is deliberately not given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unspecified;
