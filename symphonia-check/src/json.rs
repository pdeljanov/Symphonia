// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Minimal JSON object writer for the machine-readable report.

use std::fmt::Write;

pub struct JsonObject {
    fields: Vec<String>,
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl JsonObject {
    pub fn new() -> Self {
        JsonObject { fields: Vec::new() }
    }

    pub fn raw(&mut self, key: &str, value: String) -> &mut Self {
        self.fields.push(format!("{}:{value}", escape(key)));
        self
    }

    pub fn string(&mut self, key: &str, value: &str) -> &mut Self {
        self.raw(key, escape(value))
    }

    pub fn uint(&mut self, key: &str, value: u64) -> &mut Self {
        self.raw(key, value.to_string())
    }

    pub fn opt_uint(&mut self, key: &str, value: Option<u64>) -> &mut Self {
        self.raw(key, value.map_or_else(|| "null".into(), |v| v.to_string()))
    }

    pub fn float(&mut self, key: &str, value: f64) -> &mut Self {
        let text = if value.is_nan() {
            "null".to_string()
        }
        else if value.is_infinite() {
            escape(if value > 0.0 { "inf" } else { "-inf" })
        }
        else {
            value.to_string()
        };
        self.raw(key, text)
    }

    pub fn build(&self) -> String {
        format!("{{{}}}", self.fields.join(","))
    }
}

pub fn json_array(items: Vec<String>) -> String {
    format!("[{}]", items.join(","))
}
