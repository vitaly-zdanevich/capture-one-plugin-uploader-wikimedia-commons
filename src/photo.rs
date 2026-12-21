//! Metadata read from an exported JPEG, never the Capture One catalog.
use anyhow::{Context, Result, ensure};
use exif::{Exif, In, Tag, Value};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::PathBuf,
};
use time::{Date, macros::format_description};

/// Decimal degrees at the camera, with negative values south and west.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub lat: f64,
    pub lon: f64,
}

impl Location {
    pub fn valid(self) -> bool {
        (-90.0..=90.0).contains(&self.lat) && (-180.0..=180.0).contains(&self.lon)
    }
}

/// Browser-visible defaults. Keep local paths and hashes in the Rust process.
#[derive(Serialize)]
pub struct Photo {
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub sha1: String,
    pub name: String,
    pub bytes: u64,
    pub location: Option<Location>,
    pub date: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
}

impl Photo {
    /// Only accept rendered JPEGs. Read EXIF without decoding the pixel data.
    pub fn read(path: PathBuf) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let mut file = File::open(&path).context("Could not open the export.")?;
        let bytes = file.metadata()?.len();
        let mut magic = [0; 3];
        let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
        ensure!(
            (ext == "jpg" || ext == "jpeg")
                && file.read_exact(&mut magic).is_ok()
                && magic == [0xff, 0xd8, 0xff],
            "Choose JPEG in the Capture One export recipe."
        );
        file.rewind()?;
        let data = exif::Reader::new()
            .read_from_container(&mut BufReader::new(&mut file))
            .ok();
        let field = |tag| ascii(data.as_ref()?, tag).map(str::to_owned);
        let date = field(Tag::DateTimeOriginal).and_then(|value| {
            Date::parse(
                value.get(..10)?,
                format_description!("[year]:[month]:[day]"),
            )
            .ok()
            .map(|d| d.to_string())
        });
        Ok(Self {
            name: path
                .file_name()
                .context("Missing filename.")?
                .to_string_lossy()
                .into_owned(),
            path,
            bytes,
            sha1: digest(&mut file)?,
            location: data.as_ref().and_then(location),
            author: field(Tag::Artist),
            description: field(Tag::ImageDescription),
            date,
        })
    }

    /// Guard against a recipe replacing the export while the form was open.
    pub async fn open(&self) -> Result<tokio::fs::File> {
        let path = self.path.clone();
        let expected = self.sha1.clone();
        tokio::task::spawn_blocking(move || {
            let mut file = File::open(path).context("Export missing. Export the photo again.")?;
            ensure!(
                digest(&mut file)? == expected,
                "The export changed. Reopen it to review the new photo."
            );
            file.rewind()?;
            Ok(tokio::fs::File::from_std(file))
        })
        .await?
    }
}

/// MediaWiki's allimages API takes a hexadecimal SHA-1 of the exact file bytes.
fn digest(file: &mut File) -> io::Result<String> {
    file.rewind()?;
    let mut hash = Sha1::new();
    io::copy(file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn ascii(data: &Exif, tag: Tag) -> Option<&str> {
    let Value::Ascii(values) = &data.get_field(tag, In::PRIMARY)?.value else {
        return None;
    };
    let s = std::str::from_utf8(values.first()?).ok()?.trim();
    (!s.is_empty()).then_some(s)
}

/// EXIF records hemispheres separately. Never guess if a reference is missing.
fn location(data: &Exif) -> Option<Location> {
    let coordinate = |tag, reference, positive, negative| {
        let Value::Rational(parts) = &data.get_field(tag, In::PRIMARY)?.value else {
            return None;
        };
        let [d, m, s] = parts.as_slice() else {
            return None;
        };
        if m.to_f64() >= 60.0 || s.to_f64() >= 60.0 {
            return None;
        }
        let degrees = d.to_f64() + m.to_f64() / 60.0 + s.to_f64() / 3600.0;
        let hemisphere = ascii(data, reference)?;
        if hemisphere == positive {
            Some(degrees)
        } else if hemisphere == negative {
            Some(-degrees)
        } else {
            None
        }
    };
    let point = Location {
        lat: coordinate(Tag::GPSLatitude, Tag::GPSLatitudeRef, "N", "S")?,
        lon: coordinate(Tag::GPSLongitude, Tag::GPSLongitudeRef, "E", "W")?,
    };
    point.valid().then_some(point)
}
