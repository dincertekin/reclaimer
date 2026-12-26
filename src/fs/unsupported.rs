//! Filesystems Reclaimer recognises but can't read yet. Knowing they're there
//! matters: without their records, files that still exist look the same as
//! deleted ones.

use std::io;

use crate::source::Window;

/// (name, where its signature is in the volume, the signature)
const SIGNATURES: &[(&str, u64, &[u8])] = &[
    ("APFS", 32, b"NXSB"),
    ("HFS+", 1024, b"H+"),
    ("HFS+", 1024, b"HX"),
    ("ext4", 1024 + 56, &[0x53, 0xEF]), // ext2 and ext3 too
    ("XFS", 0, b"XFSB"),
    ("Btrfs", 0x1_0040, b"_BHRfS_M"),
    ("ReFS", 3, b"ReFS\0"),
];

/// The filesystem of the volume at `offset`, if it is one of these.
pub fn detect(w: &mut Window, offset: u64) -> io::Result<Option<&'static str>> {
    for &(name, at, signature) in SIGNATURES {
        if w.bytes(offset.saturating_add(at), signature.len())? == signature {
            return Ok(Some(name));
        }
    }
    Ok(None)
}
