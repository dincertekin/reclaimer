//! Windows: drives are \\.\PhysicalDrive0, 1, 2, ... We ask each one for its
//! size and model, then ask each volume which physical drive it is on and
//! where it is mounted: at drive letters, in folders, or both.

use std::fs::{File, OpenOptions};
use std::io;
use std::mem;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{
    BusTypeMmc, BusTypeSd, BusTypeUsb, FILE_SHARE_READ, FILE_SHARE_WRITE, FindFirstVolumeW,
    FindNextVolumeW, FindVolumeClose, GetLogicalDrives, GetVolumeInformationW,
    GetVolumePathNamesForVolumeNameW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_STORAGE_QUERY_PROPERTY,
    PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    StorageDeviceProperty,
};

use super::{Drive, elevation};
use crate::source::FileSource;

const MAX_DRIVES: u32 = 64;
/// A drive's path, up to its number.
const DRIVE_PATH: &str = r"\\.\PhysicalDrive";

pub fn list() -> io::Result<Vec<Drive>> {
    let mounts = mounts();
    let mut drives = Vec::new();
    for number in 0..MAX_DRIVES {
        let path = PathBuf::from(format!("{DRIVE_PATH}{number}"));
        // Access 0 = query only: works without administrator rights.
        let Ok(handle) = open_handle(&path, 0) else {
            continue;
        };
        let Ok((size, _)) = geometry(&handle) else {
            continue;
        };
        let (model, removable) = describe(&handle).unwrap_or_default();

        let mount_points: Vec<PathBuf> = mounts
            .iter()
            .filter(|(_, disks)| disks.contains(&number))
            .map(|(path, _)| path.clone())
            .collect();
        let name = mount_points
            .iter()
            .find_map(|m| volume_label(m))
            .unwrap_or_else(|| {
                if model.is_empty() {
                    format!("Disk {number}")
                } else {
                    model.clone()
                }
            });

        drives.push(Drive {
            path,
            name,
            model,
            size,
            removable,
            encrypted: false,
            mount_points,
        });
    }
    Ok(drives)
}

pub fn open(path: &Path) -> io::Result<FileSource> {
    let number = path
        .to_str()
        .and_then(|path| path.strip_prefix(DRIVE_PATH)?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let file = match open_read_only(number) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            elevation::open_with_authorization(number)?.ok_or_else(|| {
                io::Error::new(
                    e.kind(),
                    "Reading a drive needs administrator rights. If Windows didn\u{2019}t ask \
                     for them, right-click Reclaimer and choose \"Run as administrator\".",
                )
            })?
        }
        outcome => outcome?,
    };
    let (size, block_size) = geometry(&file)?;
    Ok(FileSource::device(file, size, block_size))
}

pub fn open_read_only(number: u32) -> io::Result<File> {
    const GENERIC_READ: u32 = 0x8000_0000;
    open_handle(Path::new(&format!("{DRIVE_PATH}{number}")), GENERIC_READ)
}

fn open_handle(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(path)
}

/// Sends an ioctl (with an optional property query) and reads its output into `T`.
fn query<T>(
    file: &File,
    code: u32,
    input: Option<&STORAGE_PROPERTY_QUERY>,
    out: &mut T,
) -> io::Result<()> {
    let (in_ptr, in_len) = match input {
        Some(q) => (
            q as *const STORAGE_PROPERTY_QUERY as *const _,
            mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
        ),
        None => (ptr::null(), 0),
    };
    let mut returned = 0u32;
    // SAFETY: the buffers are valid for the sizes given; the call is synchronous.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            in_ptr,
            in_len,
            (out as *mut T).cast(),
            mem::size_of::<T>() as u32,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// (size in bytes, bytes per sector)
fn geometry(file: &File) -> io::Result<(u64, u64)> {
    // SAFETY: DISK_GEOMETRY_EX is plain data; all-zero is a valid value.
    let mut geo: DISK_GEOMETRY_EX = unsafe { mem::zeroed() };
    query(file, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, None, &mut geo)?;
    Ok((geo.DiskSize as u64, geo.Geometry.BytesPerSector as u64))
}

/// (model, removable)
fn describe(file: &File) -> io::Result<(String, bool)> {
    let request = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // The descriptor is followed by the strings it points to.
    let mut buf = [0u64; 128];
    query(file, IOCTL_STORAGE_QUERY_PROPERTY, Some(&request), &mut buf)?;
    let bytes: &[u8] = bytemuck_bytes(&buf);
    // SAFETY: the buffer is 8-byte aligned and larger than the descriptor.
    let desc: STORAGE_DEVICE_DESCRIPTOR = unsafe { ptr::read(buf.as_ptr().cast()) };

    let text = |offset: u32| -> String {
        let start = offset as usize;
        if start == 0 || start >= bytes.len() {
            return String::new();
        }
        let end = bytes[start..]
            .iter()
            .position(|&b| b == 0)
            .map_or(bytes.len(), |n| start + n);
        String::from_utf8_lossy(&bytes[start..end])
            .trim()
            .to_string()
    };
    let model = [text(desc.VendorIdOffset), text(desc.ProductIdOffset)]
        .join(" ")
        .trim()
        .to_string();
    let removable =
        desc.RemovableMedia || [BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&desc.BusType);
    Ok((model, removable))
}

/// Every place a volume is mounted, and the physical drive numbers it spans.
fn mounts() -> Vec<(PathBuf, Vec<u32>)> {
    let mut mounts = Vec::new();
    // SAFETY: no arguments; returns a bitmask of drive letters.
    let mask = unsafe { GetLogicalDrives() };
    for (i, letter) in ('A'..='Z').enumerate() {
        if mask & (1 << i) != 0
            && let Some(disks) = disks_of(Path::new(&format!(r"\\.\{letter}:")))
        {
            mounts.push((PathBuf::from(format!("{letter}:\\")), disks));
        }
    }
    // A volume can also be mounted in a folder, with or without a letter.
    for volume in volume_names() {
        // Without its final backslash the name opens the volume itself; with
        // it, the volume's top folder.
        let Some(disks) = disks_of(Path::new(volume.trim_end_matches('\\'))) else {
            continue;
        };
        for path in mount_paths(&volume) {
            if !mounts.iter().any(|(known, _)| *known == path) {
                mounts.push((path, disks.clone()));
            }
        }
    }
    mounts
}

/// The physical drive numbers a volume spans.
fn disks_of(volume: &Path) -> Option<Vec<u32>> {
    let volume = open_handle(volume, 0).ok()?;
    // Buffer for VOLUME_DISK_EXTENTS: a u32 count, then 24-byte extents
    // (u32 disk number, padding, i64 offset, i64 length) starting at byte 8.
    let mut buf = [0u64; 1 + 3 * 16];
    query(
        &volume,
        IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
        None,
        &mut buf,
    )
    .ok()?;
    let bytes = bytemuck_bytes(&buf);
    let count = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    let disks = (0..count.min(16))
        .map(|n| u32::from_le_bytes(bytes[8 + 24 * n..12 + 24 * n].try_into().unwrap()))
        .collect();
    Some(disks)
}

/// The names of all volumes, like `\\?\Volume{1b3b1146-…}\`.
fn volume_names() -> Vec<String> {
    let mut name = [0u16; 64]; // names are 49 characters and a NUL
    let mut names = Vec::new();
    // SAFETY: `name` is sized as passed, and the handle is closed once.
    unsafe {
        let search = FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32);
        if search == INVALID_HANDLE_VALUE {
            return names;
        }
        loop {
            names.extend(strings(&name).next());
            if FindNextVolumeW(search, name.as_mut_ptr(), name.len() as u32) == 0 {
                break;
            }
        }
        FindVolumeClose(search);
    }
    names
}

/// The drive letters and folders a volume is mounted at.
fn mount_paths(volume: &str) -> Vec<PathBuf> {
    let volume: Vec<u16> = volume.encode_utf16().chain([0]).collect();
    let mut paths = vec![0u16; 32 * 1024];
    let mut len = 0u32;
    // SAFETY: `volume` is NUL-terminated and `paths` is sized as passed.
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            volume.as_ptr(),
            paths.as_mut_ptr(),
            paths.len() as u32,
            &raw mut len,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    strings(&paths).map(PathBuf::from).collect()
}

/// NUL-terminated strings back to back, ending at an empty one.
fn strings(units: &[u16]) -> impl Iterator<Item = String> + '_ {
    units
        .split(|&unit| unit == 0)
        .take_while(|string| !string.is_empty())
        .map(String::from_utf16_lossy)
}

fn volume_label(root: &Path) -> Option<String> {
    let root: Vec<u16> = root
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect();
    let mut label = [0u16; 261];
    // SAFETY: `root` is NUL-terminated and `label` is sized as passed.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        )
    };
    let len = label.iter().position(|&c| c == 0).unwrap_or(0);
    (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&label[..len]))
}

fn bytemuck_bytes(words: &[u64]) -> &[u8] {
    // SAFETY: any u64 slice is a valid byte slice of 8× the length.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), mem::size_of_val(words)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_are_listed_with_their_mount_paths() {
        let system = std::env::var("SystemDrive").unwrap() + "\\";
        let found = volume_names()
            .iter()
            .flat_map(|volume| mount_paths(volume))
            .any(|path| path == Path::new(&system));
        assert!(found, "no volume is mounted at {system}");
        assert!(
            mounts()
                .iter()
                .any(|(path, disks)| path == Path::new(&system) && !disks.is_empty())
        );
    }

    #[test]
    fn reads_string_lists() {
        let list: Vec<u16> = "C:\\\0C:\\Cards\\\0\0junk".encode_utf16().collect();
        assert_eq!(strings(&list).collect::<Vec<_>>(), ["C:\\", "C:\\Cards\\"]);
    }
}
