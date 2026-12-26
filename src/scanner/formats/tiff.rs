//! TIFF, and the camera RAW formats built on it: CR2 (Canon), NEF (Nikon),
//! ARW (Sony) and DNG. A TIFF is a set of directories (IFDs), each a list of
//! tagged values that say where the image data is. There is no end marker, so
//! the file ends where the furthest thing any directory points to ends.

use super::{Carved, Kind, Window};
use std::collections::HashSet;
use std::io;

const TIFF: Kind = Kind {
    name: "TIFF",
    ext: "tif",
};
const CR2: Kind = Kind {
    name: "CR2",
    ext: "cr2",
};
const NEF: Kind = Kind {
    name: "NEF",
    ext: "nef",
};
const ARW: Kind = Kind {
    name: "ARW",
    ext: "arw",
};
const DNG: Kind = Kind {
    name: "DNG",
    ext: "dng",
};

// Tags that matter for finding the end and telling the formats apart.
const COMPRESSION: u16 = 259;
const MAKE: u16 = 271;
const STRIP_OFFSETS: u16 = 273;
const STRIP_SIZES: u16 = 279;
const TILE_OFFSETS: u16 = 324;
const TILE_SIZES: u16 = 325;
const SUB_DIRECTORIES: u16 = 330;
const JPEG_OFFSET: u16 = 513;
const JPEG_SIZE: u16 = 514;
const EXIF_DIRECTORY: u16 = 34665;
const GPS_DIRECTORY: u16 = 34853;
const DNG_VERSION: u16 = 50706;

const JPEG_COMPRESSED: u64 = 7;

/// Real files have a handful of directories; anything more is damage.
const MAX_DIRECTORIES: usize = 64;
/// Strips or tiles in one image. A 100-megapixel DNG has a few thousand.
const MAX_CHUNKS: u64 = 1 << 18;

pub fn matches(h: &[u8]) -> bool {
    // 43 is BigTIFF. We can't carve it, but it is what a .tif may start with.
    h.len() >= 8
        && (matches!(
            &h[..4],
            b"II\x2A\0" | b"MM\0\x2A" | b"II\x2B\0" | b"MM\0\x2B"
        ))
}

pub fn carve(w: &mut Window, start: u64, limit: u64) -> io::Result<Option<Carved>> {
    let Some(header) = w.array::<12>(start)? else {
        return Ok(None);
    };
    let big_endian = header[0] == b'M';
    let mut tiff = Tiff {
        w,
        start,
        size: limit - start,
        big_endian,
        end: 8,
        has_image: false,
        damaged: false,
        make: Vec::new(),
        is_dng: false,
    };
    if tiff.u16(&header[2..4]) != 42 {
        return Ok(None);
    }

    let mut seen = HashSet::new();
    let mut waiting = vec![u64::from(tiff.u32(&header[4..8]))];
    while let Some(at) = waiting.pop() {
        if at == 0 || !seen.insert(at) {
            continue;
        }
        if seen.len() > MAX_DIRECTORIES {
            tiff.damaged = true;
            break;
        }
        tiff.directory(at, &mut waiting)?;
    }
    if !tiff.has_image {
        return Ok(None); // four common bytes, but no image behind them
    }

    let kind = if header[8..10] == *b"CR" {
        CR2
    } else if tiff.is_dng {
        DNG
    } else if tiff.make.to_ascii_uppercase().starts_with(b"NIKON") {
        NEF
    } else if tiff.make.to_ascii_uppercase().starts_with(b"SONY") {
        ARW
    } else {
        TIFF
    };
    Ok(Some(Carved {
        len: tiff.end,
        complete: !tiff.damaged,
        kind,
    }))
}

struct Tiff<'w, 'a> {
    w: &'w mut Window<'a>,
    start: u64,
    /// The most bytes the file can have.
    size: u64,
    big_endian: bool,
    /// Where the furthest thing found so far ends.
    end: u64,
    has_image: bool,
    /// Something points outside the file, or not at what it should.
    damaged: bool,
    make: Vec<u8>,
    is_dng: bool,
}

/// One tagged value: how many there are, of what type, and where.
struct Entry {
    kind: u16,
    count: u64,
    /// Offset of the values in the file. Up to 4 bytes sit in the entry.
    at: u64,
}

impl Tiff<'_, '_> {
    fn u16(&self, b: &[u8]) -> u16 {
        let bytes = [b[0], b[1]];
        if self.big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    }

    fn u32(&self, b: &[u8]) -> u32 {
        let bytes = [b[0], b[1], b[2], b[3]];
        if self.big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    }

    /// Notes that `len` bytes at `at` belong to the file. False if they
    /// can't.
    fn claim(&mut self, at: u64, len: u64) -> bool {
        match at.checked_add(len).filter(|&end| end <= self.size) {
            Some(end) => {
                self.end = self.end.max(end);
                true
            }
            None => {
                self.damaged = true;
                false
            }
        }
    }

    /// Reads the directory at `at`, and adds those it points to.
    fn directory(&mut self, at: u64, waiting: &mut Vec<u64>) -> io::Result<()> {
        let Some(count) = self.w.array::<2>(self.start.saturating_add(at))? else {
            self.damaged = true;
            return Ok(());
        };
        let count = u64::from(self.u16(&count));
        if count == 0 || !self.claim(at, 2 + count * 12) {
            self.damaged = true;
            return Ok(());
        }
        let entries = self
            .w
            .bytes(self.start + at + 2, count as usize * 12)?
            .to_vec();

        let mut compression = 0;
        let (mut strips, mut strip_sizes) = (None, None);
        let (mut tiles, mut tile_sizes) = (None, None);
        let (mut jpeg, mut jpeg_size) = (None, None);
        for (i, bytes) in entries.as_chunks::<12>().0.iter().enumerate() {
            let Some(entry) = self.entry(bytes, at + 2 + i as u64 * 12) else {
                continue;
            };
            match self.u16(&bytes[..2]) {
                COMPRESSION => compression = self.first(&entry)?,
                MAKE if self.make.is_empty() => {
                    let len = entry.count.min(16) as usize;
                    self.make = self.w.bytes(self.start + entry.at, len)?.to_vec();
                }
                STRIP_OFFSETS => strips = Some(entry),
                STRIP_SIZES => strip_sizes = Some(entry),
                TILE_OFFSETS => tiles = Some(entry),
                TILE_SIZES => tile_sizes = Some(entry),
                JPEG_OFFSET => jpeg = Some(entry),
                JPEG_SIZE => jpeg_size = Some(entry),
                SUB_DIRECTORIES | EXIF_DIRECTORY | GPS_DIRECTORY => {
                    waiting.extend(self.numbers(&entry, MAX_DIRECTORIES as u64)?);
                }
                DNG_VERSION => self.is_dng = true,
                _ => {}
            }
        }
        let is_jpeg = compression == JPEG_COMPRESSED;
        self.image(strips, strip_sizes, is_jpeg)?;
        self.image(tiles, tile_sizes, is_jpeg)?;
        self.image(jpeg, jpeg_size, true)?;

        // The next directory follows the entries. A few cameras leave it out
        // at the very end of the file.
        if let Some(next) = self.w.array::<4>(self.start + at + 2 + count * 12)? {
            let next = u64::from(self.u32(&next));
            if next != 0 && next < self.size {
                self.claim(at + 2 + count * 12, 4);
                waiting.push(next);
            }
        }
        Ok(())
    }

    /// `at` is the entry's own offset. `None` for a type we don't know, or
    /// values outside the file.
    fn entry(&mut self, bytes: &[u8; 12], at: u64) -> Option<Entry> {
        let kind = self.u16(&bytes[2..4]);
        let count = u64::from(self.u32(&bytes[4..8]));
        let size = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let len = count * size; // both under 2³²: can't overflow
        let at = if len <= 4 {
            at + 8
        } else {
            u64::from(self.u32(&bytes[8..12]))
        };
        self.claim(at, len).then_some(Entry { kind, count, at })
    }

    /// An entry's values, when they are whole numbers.
    fn numbers(&mut self, entry: &Entry, max: u64) -> io::Result<Vec<u64>> {
        let width = match entry.kind {
            3 => 2,
            4 | 13 => 4,
            _ => return Ok(Vec::new()),
        };
        if entry.count > max {
            self.damaged = true;
            return Ok(Vec::new());
        }
        let bytes = self
            .w
            .bytes(self.start + entry.at, entry.count as usize * width)?
            .to_vec();
        Ok(bytes
            .chunks_exact(width)
            .map(|b| match width {
                2 => u64::from(self.u16(b)),
                _ => u64::from(self.u32(b)),
            })
            .collect())
    }

    fn first(&mut self, entry: &Entry) -> io::Result<u64> {
        let numbers = self.numbers(entry, 16)?;
        Ok(numbers.first().copied().unwrap_or(0))
    }

    /// Image data, in one or more chunks. JPEG chunks have to start like a
    /// JPEG: when one doesn't, the file was fragmented or overwritten.
    fn image(
        &mut self,
        offsets: Option<Entry>,
        sizes: Option<Entry>,
        is_jpeg: bool,
    ) -> io::Result<()> {
        let (Some(offsets), Some(sizes)) = (offsets, sizes) else {
            return Ok(());
        };
        let offsets = self.numbers(&offsets, MAX_CHUNKS)?;
        let sizes = self.numbers(&sizes, MAX_CHUNKS)?;
        for (&at, &len) in offsets.iter().zip(&sizes) {
            if len == 0 || !self.claim(at, len) {
                continue;
            }
            self.has_image = true;
            if is_jpeg && self.w.array::<2>(self.start + at)? != Some([0xFF, 0xD8]) {
                self.damaged = true;
            }
        }
        Ok(())
    }
}

/// A small DNG: a thumbnail in the first directory, the RAW image in a
/// sub-directory, and the camera's name stored after both.
#[cfg(test)]
pub fn sample() -> Vec<u8> {
    build(false, b"Example\0", true)
}

#[cfg(test)]
fn build(big_endian: bool, make: &[u8], dng: bool) -> Vec<u8> {
    let n16 = |v: u16| {
        if big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    };
    let n32 = |v: u32| {
        if big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    };
    let directory = |entries: &[(u16, u16, u32, u32)]| {
        let mut out = n16(entries.len() as u16).to_vec();
        for &(tag, kind, count, value) in entries {
            out.extend(n16(tag));
            out.extend(n16(kind));
            out.extend(n32(count));
            out.extend(n32(value));
        }
        out.extend(n32(0)); // no next directory
        out
    };
    let mut file = if big_endian {
        b"MM\0\x2A".to_vec()
    } else {
        b"II\x2A\0".to_vec()
    };
    file.extend(n32(8));
    let last_tag = if dng { DNG_VERSION } else { 50_000 };
    file.extend(directory(&[
        (MAKE, 2, make.len() as u32, 600),
        (STRIP_OFFSETS, 4, 1, 200),
        (STRIP_SIZES, 4, 1, 100),
        (SUB_DIRECTORIES, 4, 1, 120),
        (last_tag, 4, 1, 1),
    ]));
    file.resize(120, 0);
    file.extend(directory(&[
        (STRIP_OFFSETS, 4, 1, 300),
        (STRIP_SIZES, 4, 1, 300),
    ]));
    file.resize(200, 0);
    file.resize(600, 0x5A);
    file.extend(make);
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::formats::carve_vec;

    #[test]
    fn ends_after_the_furthest_data_in_either_byte_order() {
        for (big_endian, make, dng, kind) in [
            (false, &b"Example\0"[..], true, DNG),
            (true, b"NIKON CORPORATION\0", false, NEF),
            (false, b"SONY\0\0\0\0", false, ARW),
            (true, b"Scanner\0", false, TIFF),
        ] {
            let file = build(big_endian, make, dng);
            let mut data = file.clone();
            data.extend([0xAA; 500]);
            assert!(matches(&data));
            assert_eq!(
                carve_vec(data, carve),
                Some(Carved::complete(file.len() as u64, kind))
            );
        }
    }

    #[test]
    fn cut_short_is_partial() {
        let mut file = sample();
        file.truncate(550); // inside the RAW image
        let carved = carve_vec(file, carve).unwrap();
        assert!(!carved.complete);
    }

    #[test]
    fn a_header_without_an_image_is_rejected() {
        let mut data = b"II\x2A\0\x08\0\0\0".to_vec();
        data.resize(512, 0);
        assert_eq!(carve_vec(data, carve), None);
    }

    /// Made by macOS's `sips`, from one of the photos in photos.img.
    #[test]
    fn a_tiff_written_by_another_program() {
        let file =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/photo.tif")).unwrap();
        let mut data = file.clone();
        data.extend([0xAA; 4096]);
        assert_eq!(
            carve_vec(data, carve),
            Some(Carved::complete(file.len() as u64, TIFF))
        );
    }
}
