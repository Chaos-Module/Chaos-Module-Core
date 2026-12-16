// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]
type Result<T> = core::result::Result<T, i32>;
const BAD: i32 = -74;
#[path = "../core/src/platform/p67_apps/json.rs"]
mod json;
#[path = "../core/src/platform/p67_apps/catalog.rs"]
mod catalog;
#[path = "../core/src/platform/p67_apps/prefs.rs"]
mod prefs;
