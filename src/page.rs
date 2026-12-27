//! Validate the final filename and construct an own-work Commons file page.
use crate::photo::{Extension, Location};
use anyhow::{Result, ensure};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use time::{Date, macros::format_description};

/// Camera-name rules adapted from PWAWikimediaCommonsUploader/src/naming.ts.
/// Check the combined title to prevent a generic prefix bypassing the guard.
static GENERIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^(_*img_|_*(mv)?i?mg[p_\x20-]?e?\d{3}|img[_\x20-][\da-f]{6,}$|
    _*(dsc[fno]?|dcp|pict|pxl|vid|mov|gopr|duw|cimg|sdc|pana|hpim|kimg|snv|mvc)[_\x20-]?\d|
    (im|ex)\d{3,}$|p[\da-f]\d{6}|dcim\b|1\d+-\d+(_img)?$|dc\d+[sml]$|
    (test|scan)[\d\s]*$|file_\d+_|whatsapp[\x20_-](image|video)|wechatimg|kakaotalk|
    picsart|inshot|robloxscreenshot|(fb_img|received|screenshot)[_\x20-]?\d|
    win_\d{8}\b|(c360|wp)_\d|s-l\d+$|[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}|
    \d{8}[_\x20-]\d{6}|\P{L}*$)",
    )
    .expect("valid filename rules")
});

/// One shared, non-destructive rename rule for the current batch.
#[derive(Default, Deserialize, Serialize)]
pub struct Rename {
    pub prefix: String,
    pub pattern: String,
    pub replacement: String,
}

impl Rename {
    /// Compile once for the preview. Limit both regex size and expansion length.
    pub fn compile(&self) -> Result<Option<Regex>> {
        if self.pattern.is_empty() {
            return Ok(None);
        }
        ensure!(
            self.pattern.len() <= 512 && self.replacement.len() <= 512,
            "Shorten the rename rule."
        );
        Ok(Some(
            RegexBuilder::new(&self.pattern)
                .size_limit(1024 * 1024)
                .build()
                .map_err(|_| anyhow::anyhow!("Invalid or overly complex regular expression."))?,
        ))
    }

    pub fn apply(&self, rule: Option<&Regex>, title: &str, extension: Extension) -> Result<String> {
        ensure!(
            title.len() <= 512 && self.prefix.len() <= 512,
            "Shorten the title or prefix."
        );
        let title = match rule {
            Some(rule) => rule.replace_all(stem(title), self.replacement.as_str()),
            None => title.into(),
        };
        filename(&self.prefix, &title, extension)
    }
}

/// A typed or pasted suffix must not change the export's actual format.
fn stem(title: &str) -> &str {
    let title = title.trim();
    match title.rsplit_once('.') {
        Some((base, ext)) if Extension::parse(ext).is_some() => base.trim(),
        _ => title,
    }
}

/// Preserve a deliberate separator at the end of the prefix, like the PWA.
pub fn filename(prefix: &str, title: &str, extension: Extension) -> Result<String> {
    let base = stem(title);
    ensure!(!base.is_empty(), "Enter a title.");
    let name = format!("{prefix}{base}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let suffix = extension.suffix();
    ensure!(
        !name.contains(['#', '<', '>', '[', ']', '|', '{', '}', ':', '/', '\\'])
            && name.len() + 1 + suffix.len() <= 240,
        "Use a shorter title without special filename characters."
    );
    ensure!(
        !GENERIC.is_match(&name),
        "Generic filename. Add a descriptive prefix or change the title."
    );
    Ok(format!("{name}.{suffix}"))
}

#[derive(Deserialize, Serialize)]
pub enum License {
    #[serde(rename = "cc-by-4.0")]
    Attribution,
    #[serde(rename = "cc-by-sa-4.0")]
    ShareAlike,
    #[serde(rename = "cc0")]
    Zero,
}

/// The title is the base of the uploaded filename. All metadata is plain text.
#[derive(Deserialize, Serialize)]
pub struct Page {
    pub rename: Rename,
    pub title: String,
    pub description: String,
    pub author: String,
    pub date: String,
    pub license: License,
    pub categories: Vec<String>,
    pub location: Option<Location>,
}

/// Neutralize wikitext markup in plain text and EXIF-provided strings.
fn plain(text: &str) -> String {
    text.trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "&#124;")
        .replace('{', "&#123;")
        .replace('}', "&#125;")
        .replace('[', "&#91;")
        .replace(']', "&#93;")
        .replace('\'', "&#39;")
        .replace('~', "&#126;")
        .replace('\n', "<br />")
        .replace('\r', "")
}

pub fn category(raw: &str) -> String {
    let value = raw.trim();
    let name = match value.split_once(':') {
        Some((ns, name)) if ns.eq_ignore_ascii_case("category") => name,
        _ => value,
    };
    name.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl Page {
    /// A missing author credits the login account without the Bot Password suffix.
    pub fn wikitext(&self, account: &str) -> Result<String> {
        ensure!(!self.description.trim().is_empty(), "Enter a description.");
        ensure!(
            self.date.is_empty()
                || Date::parse(&self.date, format_description!("[year]-[month]-[day]")).is_ok(),
            "Check the capture date."
        );
        let author = if self.author.trim().is_empty() {
            let name = plain(account);
            format!("[[User:{name}|{name}]]")
        } else {
            plain(&self.author)
        };
        let mut text = format!(
            "=={{{{int:filedesc}}}}==\n{{{{Information\n|description={}\n|date={}\n|source={{{{own}}}}\n|author={author}\n}}}}\n",
            plain(&self.description),
            self.date
        );
        if let Some(point) = self.location {
            ensure!(point.valid(), "Check the latitude and longitude.");
            text.push_str(&format!(
                "{{{{Location|{:.6}|{:.6}}}}}\n",
                point.lat, point.lon
            ));
        }
        let tag = match self.license {
            License::Attribution => "cc-by-4.0",
            License::ShareAlike => "cc-by-sa-4.0",
            License::Zero => "cc-zero",
        };
        text.push_str(&format!(
            "\n=={{{{int:license-header}}}}==\n{{{{self|{tag}}}}}\n"
        ));
        let mut seen = std::collections::HashSet::new();
        for raw in &self.categories {
            let name = category(raw);
            ensure!(
                !name.is_empty() && !name.contains(['#', '<', '>', '[', ']', '|', '{', '}']),
                "Check the category names."
            );
            if seen.insert(name.to_lowercase()) {
                text.push_str(&format!("\n[[Category:{name}]]"));
            }
        }
        Ok(text)
    }
}
