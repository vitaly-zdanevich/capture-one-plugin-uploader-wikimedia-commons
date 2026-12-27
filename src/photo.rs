//! Metadata read from the exported image, never the Capture One catalog.
mod tiff;
pub use tiff::preview as tiff_preview;

use anyhow::{Context, Result, bail, ensure};
use exif::{Exif, In, Tag, Value};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Seek},
    path::PathBuf,
};
use time::{Date, macros::format_description};

/// Only the server determines the public suffix. Keep the existing JPEG naming rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extension {
    Jpg,
    Png,
    Tif,
    Tiff,
}

impl Extension {
    pub fn parse(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Some(Self::Jpg),
            "png" => Some(Self::Png),
            "tif" => Some(Self::Tif),
            "tiff" => Some(Self::Tiff),
            _ => None,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Jpg => "jpg",
            Self::Png => "png",
            Self::Tif => "tif",
            Self::Tiff => "tiff",
        }
    }
}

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

    /// Never guess a missing hemisphere.
    fn from_dms(lat: [f64; 3], ns: &str, lon: [f64; 3], ew: &str) -> Option<Self> {
        let degrees = |[d, m, s]: [f64; 3]| (m < 60. && s < 60.).then_some(d + m / 60. + s / 3600.);
        let point = Self {
            lat: match ns {
                "N" => degrees(lat)?,
                "S" => -degrees(lat)?,
                _ => return None,
            },
            lon: match ew {
                "E" => degrees(lon)?,
                "W" => -degrees(lon)?,
                _ => return None,
            },
        };
        point.valid().then_some(point)
    }
}

#[derive(Default)]
struct Metadata {
    location: Option<Location>,
    date: Option<String>,
    author: Option<String>,
    description: Option<String>,
}

/// Browser-visible defaults. Keep local paths and hashes in the Rust process.
#[derive(Serialize)]
pub struct Photo {
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub sha1: String,
    #[serde(skip)]
    pub extension: Extension,
    pub name: String,
    pub bytes: u64,
    pub location: Option<Location>,
    pub date: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
}

impl Photo {
    /// Require a matching extension and signature before inspecting metadata.
    pub fn read(path: PathBuf) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let mut file = BufReader::new(File::open(&path).context("Could not open the export.")?);
        let bytes = file.get_ref().metadata()?.len();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(Extension::parse)
            .context("Choose JPEG, PNG or TIFF in the Capture One export recipe.")?;
        let magic = file.fill_buf()?;
        let metadata = match extension {
            Extension::Jpg if magic.starts_with(b"\xff\xd8\xff") => exif_metadata(&mut file),
            Extension::Png if magic.starts_with(b"\x89PNG\r\n\x1a\n") => {
                png::Decoder::new(&mut file)
                    .read_header_info()
                    .context("Cannot read this PNG export.")?;
                file.rewind()?;
                exif_metadata(&mut file)
            }
            Extension::Tif | Extension::Tiff
                if magic.starts_with(b"II*\0") || magic.starts_with(b"MM\0*") =>
            {
                tiff::metadata(&mut file)?
            }
            _ => bail!("The file does not match its extension. Export a JPEG, PNG or TIFF."),
        };
        let date = metadata.date.and_then(|value| {
            Date::parse(
                value.get(..10)?,
                format_description!("[year]:[month]:[day]"),
            )
            .ok()
            .map(|d| d.to_string())
        });
        Ok(Self {
            extension,
            name: path
                .file_name()
                .context("Missing filename.")?
                .to_string_lossy()
                .into_owned(),
            path,
            bytes,
            sha1: digest(&mut file.into_inner())?,
            location: metadata.location,
            author: metadata.author,
            description: metadata.description,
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

fn exif_metadata(file: &mut BufReader<File>) -> Metadata {
    let Ok(data) = exif::Reader::new().read_from_container(file) else {
        return Metadata::default();
    };
    let field = |tag| ascii(&data, tag).map(str::to_owned);
    Metadata {
        author: field(Tag::Artist),
        description: field(Tag::ImageDescription),
        date: field(Tag::DateTimeOriginal),
        location: location(&data),
    }
}

fn ascii(data: &Exif, tag: Tag) -> Option<&str> {
    let Value::Ascii(values) = &data.get_field(tag, In::PRIMARY)?.value else {
        return None;
    };
    let s = std::str::from_utf8(values.first()?).ok()?.trim();
    (!s.is_empty()).then_some(s)
}

fn location(data: &Exif) -> Option<Location> {
    let coordinate = |tag| {
        let Value::Rational(parts) = &data.get_field(tag, In::PRIMARY)?.value else {
            return None;
        };
        let [d, m, s] = parts.as_slice() else {
            return None;
        };
        Some([d.to_f64(), m.to_f64(), s.to_f64()])
    };
    Location::from_dms(
        coordinate(Tag::GPSLatitude)?,
        ascii(data, Tag::GPSLatitudeRef)?,
        coordinate(Tag::GPSLongitude)?,
        ascii(data, Tag::GPSLongitudeRef)?,
    )
}
