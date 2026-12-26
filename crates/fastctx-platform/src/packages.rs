//! Current-user Windows package discovery. Asking the package registry
//! does not launch a shell or the application on the interactive desktop.

use std::{ffi::OsString, io, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
};

pub fn installed(family: &str) -> io::Result<Vec<PathBuf>> {
    if family.is_empty() || family.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let family: Vec<_> = family.encode_utf16().chain([0]).collect();
    let (mut count, mut length) = (0, 0);
    // SAFETY: the family is NUL-terminated. The sizing call writes only the two lengths.
    let status =
        unsafe { GetPackagesByPackageFamily(family.as_ptr(), &mut count, null_mut(), &mut length, null_mut()) };
    if status == ERROR_SUCCESS && count == 0 {
        return Ok(Vec::new());
    }
    if status != ERROR_INSUFFICIENT_BUFFER || count == 0 || count > 1024 || length == 0 || length > 1_048_576 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let mut names = vec![null_mut(); count as usize];
    let mut storage = vec![0u16; length as usize];
    // SAFETY: each array has the requested capacity; names point into storage,
    // which stays alive through both path lookups. Reject a concurrent resize.
    let status = unsafe {
        GetPackagesByPackageFamily(family.as_ptr(), &mut count, names.as_mut_ptr(), &mut length, storage.as_mut_ptr())
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let mut folders = Vec::new();
    for name in names.into_iter().take(count as usize) {
        if name.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut size = 0;
        // SAFETY: name is one of the full names returned in storage above.
        let status = unsafe { GetPackagePathByFullName(name, &mut size, null_mut()) };
        if status != ERROR_INSUFFICIENT_BUFFER || size == 0 || size > 32768 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut path = vec![0u16; size as usize];
        // SAFETY: size is in UTF-16 code units, including the terminating NUL.
        let status = unsafe { GetPackagePathByFullName(name, &mut size, path.as_mut_ptr()) };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let end = path.iter().position(|&ch| ch == 0).ok_or(io::ErrorKind::InvalidData)?;
        folders.push(PathBuf::from(OsString::from_wide(&path[..end])));
    }
    Ok(folders)
}
