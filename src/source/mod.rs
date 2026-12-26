//! Where bytes come from. A `BlockSource` is anything we can read at an
//! arbitrary offset — a disk image file or a physical drive. The scanner only
//! ever talks to this trait.

pub mod drives;
mod window;

pub use window::Window;

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub trait BlockSource {
    /// Total size in bytes.
    fn size(&self) -> u64;

    /// Smallest readable unit. Raw devices reject reads that are not aligned
    /// to it, so callers align every read to this.
    fn block_size(&self) -> u64 {
        512
    }

    /// Fills `buf` from `offset`. Returns fewer bytes than requested only at
    /// the end of the source.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

/// A source backed by an open file: a disk image or a raw device.
pub struct FileSource {
    file: File,
    size: u64,
    block_size: u64,
}

impl FileSource {
    /// Opens a disk image file (.img, .dd, .raw, ...).
    pub fn image(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            file,
            size,
            block_size: 512,
        })
    }

    /// Wraps an already-opened device. Devices can't report their own size
    /// through file metadata, so the platform code supplies it.
    pub(crate) fn device(file: File, size: u64, block_size: u64) -> Self {
        Self {
            file,
            size,
            block_size: block_size.max(512),
        }
    }

    /// A second handle to the same source. Reads are positional, so the two
    /// never disturb each other — and a drive needs only one permission prompt.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            file: self.file.try_clone()?,
            ..*self
        })
    }
}

impl BlockSource for FileSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn block_size(&self) -> u64 {
        self.block_size
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        // A single read may return less than asked even mid-file, so loop
        // until the buffer is full or we reach the end.
        let mut filled = 0;
        while filled < buf.len() {
            match read_at(&self.file, &mut buf[filled..], offset + filled as u64) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(filled)
    }
}

/// A source whose reads fail with `Interrupted` once `cancel` is set. A bad
/// area can take many slow reads, and stopping shouldn't wait for them.
pub struct Cancellable<'a> {
    pub inner: FileSource,
    pub cancel: &'a AtomicBool,
    /// Called for every block that can't be read.
    pub on_unreadable: &'a dyn Fn(),
}

impl BlockSource for Cancellable<'_> {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn block_size(&self) -> u64 {
        self.inner.block_size()
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let result = self.inner.read_at(offset, buf);
        // A large read that fails is tried again block by block, so only a
        // single block is certain to be lost.
        if result.is_err() && buf.len() as u64 <= self.block_size() {
            (self.on_unreadable)();
        }
        result
    }
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// One stretch of a file being recovered. Files carved by content are one
/// `Disk` piece; files found through a filesystem may be fragmented, sparse,
/// or (tiny NTFS files) stored inline in the filesystem's own records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Disk { offset: u64, len: u64 },
    Zeros(u64),
    Bytes(Vec<u8>),
}

/// What `save` managed to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub len: u64,
    /// False when the source ended early or some of it couldn't be read.
    /// Unreadable blocks are saved as zeros.
    pub complete: bool,
}

/// Writes the pieces, in order, to a new file at `path`. Damage on the source
/// makes the result incomplete. An error means that saving can't go on: the
/// file can't be written, the drive is gone, or the scan was stopped. No
/// half-written file is left behind then.
pub fn save(src: &mut dyn BlockSource, pieces: &[Piece], path: &Path) -> io::Result<Saved> {
    write_pieces(src, pieces, path).inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

fn write_pieces(src: &mut dyn BlockSource, pieces: &[Piece], path: &Path) -> io::Result<Saved> {
    let mut out = BufWriter::new(File::create(path)?);
    let mut window = Window::new(src);
    // A corrupt record can claim any size. No file is given more bytes than
    // the source has, so it can't fill the user's disk with zeros.
    let max_len = window.size();
    let mut saved = Saved {
        len: 0,
        complete: true,
    };
    for piece in pieces {
        let room = max_len - saved.len;
        match piece {
            Piece::Disk { offset, len } => {
                let end = offset.saturating_add((*len).min(room));
                let mut pos = *offset;
                while pos < end {
                    let chunk = window.bytes(pos, (end - pos).min(1 << 20) as usize)?;
                    if chunk.is_empty() {
                        break; // past the end of the source
                    }
                    out.write_all(chunk)?;
                    let read = chunk.len() as u64;
                    saved.complete &= window.was_readable(pos, read);
                    saved.len += read;
                    pos += read;
                }
                if pos - offset < *len {
                    saved.complete = false;
                    break;
                }
            }
            Piece::Zeros(len) => {
                saved.len += io::copy(&mut io::repeat(0).take((*len).min(room)), &mut out)?;
                if *len > room {
                    saved.complete = false;
                    break;
                }
            }
            Piece::Bytes(bytes) => {
                out.write_all(bytes)?;
                saved.len = saved.len.saturating_add(bytes.len() as u64).min(max_len);
            }
        }
    }
    out.flush()?;
    Ok(saved)
}

/// In-memory source, so tests can build disk images on the fly.
#[cfg(test)]
impl BlockSource for Vec<u8> {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let start = (offset as usize).min(self.len());
        let n = buf.len().min(self.len() - start);
        buf[..n].copy_from_slice(&self[start..start + n]);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::window::tests::Flaky;
    use super::*;

    fn save_pieces(name: &str, src: &mut dyn BlockSource, pieces: &[Piece]) -> (Saved, Vec<u8>) {
        let path = std::env::temp_dir().join(format!("reclaimer-{name}-{}", std::process::id()));
        let saved = save(src, pieces, &path).unwrap();
        let written = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (saved, written)
    }

    #[test]
    fn unreadable_blocks_make_a_file_incomplete() {
        let mut src = Flaky {
            data: vec![7; 4096],
            bad: 1024..1536,
        };
        let piece = |offset, len| [Piece::Disk { offset, len }];

        let (saved, written) = save_pieces("bad", &mut src, &piece(512, 2048));
        assert!(!saved.complete);
        assert_eq!(saved.len, 2048);
        assert_eq!(
            written,
            [vec![7; 512], vec![0; 512], vec![7; 1024]].concat()
        );

        // Damage elsewhere on the drive doesn't count against a file.
        let (saved, _) = save_pieces("good", &mut src, &piece(1536, 2048));
        assert!(saved.complete);
    }

    #[test]
    fn impossible_sizes_are_cut_short() {
        let mut src = vec![7_u8; 4096];
        for (name, piece, len) in [
            (
                "past-end",
                Piece::Disk {
                    offset: 1024,
                    len: u64::MAX,
                },
                3072,
            ),
            (
                "outside",
                Piece::Disk {
                    offset: u64::MAX,
                    len: 1,
                },
                0,
            ),
            ("zeros", Piece::Zeros(u64::MAX), 4096),
        ] {
            let (saved, written) = save_pieces(name, &mut src, &[piece]);
            assert_eq!(
                saved,
                Saved {
                    len,
                    complete: false
                },
                "{name}"
            );
            assert_eq!(written.len() as u64, len, "{name}");
        }
    }
}
