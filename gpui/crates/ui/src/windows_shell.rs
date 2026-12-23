//! The Win32 shell calls the Windows build needs where macOS uses its own
//! tools: opening a file or link with the associated program, revealing a file
//! in Explorer, the Recycle Bin, the sound file's playback, and the system's
//! open / save / folder dialogs (the shell's own `osascript` dialogs on macOS).

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::{
    BROWSEINFOW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHBrowseForFolderW,
    SHFileOperationW, SHFILEOPSTRUCTW, SHGetPathFromIDListW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// `text` as a NUL-terminated UTF-16 string for a Win32 call.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A dialog's filter: `pairs` of (description, pattern), as Win32 expects:
/// `description\0pattern\0…\0\0`. The buffer is returned so the caller keeps
/// it alive while the dialog runs.
fn filter_string(pairs: &[(&str, &str)]) -> Vec<u16> {
    let mut filter: Vec<u16> = Vec::new();
    for (description, pattern) in pairs {
        filter.extend(description.encode_utf16());
        filter.push(0);
        filter.extend(pattern.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    filter
}

/// Hands a file or address to the system: opened with its associated
/// program (a link with the browser).
pub(crate) fn open_target(target: &OsStr) -> std::io::Result<()> {
    let verb = wide("open");
    let file: Vec<u16> = target.encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: every string is NUL-terminated and lives for the call; no
    // window or parameters are passed.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value greater than 32 on success.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "ShellExecuteW failed ({})",
            result as isize
        )))
    }
}

/// Opens `path`'s folder in Explorer with the file itself selected.
pub(crate) fn reveal_in_explorer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    let mut command = std::process::Command::new("explorer.exe");
    command.raw_arg(format!("/select,\"{}\"", path.display()));
    command.spawn().map(|_| ())
}

/// Sends a file (or folder) to the Recycle Bin. SHFileOperationW wants a
/// double-NUL-terminated path; `FOF_WANTNUKEWARNING` asks first when the
/// item's drive has no Recycle Bin and it would be deleted for good.
pub(crate) fn trash(path: &Path) -> std::io::Result<()> {
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0);
    // SAFETY: SHFILEOPSTRUCTW is a plain C struct; all zeros is a valid value.
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = from.as_ptr();
    operation.fFlags = (FOF_ALLOWUNDO
        | FOF_NOCONFIRMATION
        | FOF_NOERRORUI
        | FOF_SILENT
        | FOF_WANTNUKEWARNING) as u16;
    // SAFETY: `operation` points at `from`, which outlives the call; hwnd and
    // pTo are null as documented.
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 {
        return Err(std::io::Error::other(format!(
            "SHFileOperationW failed ({result})"
        )));
    }
    if operation.fAnyOperationsAborted != 0 {
        return Err(std::io::Error::other("the Recycle Bin refused the file"));
    }
    Ok(())
}

/// Plays `file` through Windows' own sound player, asynchronously.
pub(crate) fn play_sound(file: &str) {
    let path = wide(file);
    // SAFETY: `path` is NUL-terminated for the call; the asynchronous mode
    // returns at once and the sound player copies the name.
    unsafe {
        PlaySoundW(
            path.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// The strings of an open dialog's file buffer: one full path (single
/// selection), or the folder followed by the names chosen in it (multiple
/// selection, `OFN_EXPLORER`).
fn file_buffer_paths(buffer: &[u16]) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut start = 0;
    while start < buffer.len() {
        let end = buffer[start..]
            .iter()
            .position(|&c| c == 0)
            .map_or(buffer.len(), |at| start + at);
        if end == start {
            break;
        }
        parts.push(String::from_utf16_lossy(&buffer[start..end]));
        start = end + 1;
    }
    match parts.len() {
        0 => Vec::new(),
        1 => parts,
        _ => {
            let folder = PathBuf::from(&parts[0]);
            parts[1..]
                .iter()
                .map(|name| folder.join(name).to_string_lossy().into_owned())
                .collect()
        }
    }
}

/// The system's Open dialog: the chosen file(s), in the order they are
/// listed; empty when cancelled.
pub(crate) fn pick_files(prompt: &str, filter: &[(&str, &str)], multiple: bool) -> Vec<String> {
    let title = wide(prompt);
    let filter = filter_string(filter);
    let mut buffer = vec![0u16; 32768];
    // SAFETY: OPENFILENAMEW is a plain C struct; all zeros is a valid value.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = std::ptr::null_mut();
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buffer.as_mut_ptr();
    ofn.nMaxFile = buffer.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER
        | OFN_FILEMUSTEXIST
        | OFN_PATHMUSTEXIST
        | OFN_NOCHANGEDIR
        | if multiple { OFN_ALLOWMULTISELECT } else { 0 };
    // SAFETY: all pointers in `ofn` point at buffers alive for the call.
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return Vec::new();
    }
    file_buffer_paths(&buffer)
}

/// The system's Save dialog with `suggested` as its name; None when
/// cancelled.
pub(crate) fn pick_save(
    prompt: &str,
    suggested: &str,
    filter: &[(&str, &str)],
    extension: &str,
) -> Option<String> {
    let title = wide(prompt);
    let filter = filter_string(filter);
    let extension = wide(extension);
    let mut buffer = vec![0u16; 1024];
    let suggested: Vec<u16> = suggested.encode_utf16().collect();
    let take = suggested.len().min(buffer.len() - 1);
    buffer[..take].copy_from_slice(&suggested[..take]);
    // SAFETY: OPENFILENAMEW is a plain C struct; all zeros is a valid value.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = std::ptr::null_mut();
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buffer.as_mut_ptr();
    ofn.nMaxFile = buffer.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = extension.as_ptr();
    ofn.Flags = OFN_EXPLORER
        | OFN_OVERWRITEPROMPT
        | OFN_PATHMUSTEXIST
        | OFN_HIDEREADONLY
        | OFN_NOCHANGEDIR;
    // SAFETY: all pointers in `ofn` point at buffers alive for the call.
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(0);
    (end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// The system's folder picker; None when cancelled.
pub(crate) fn pick_folder(prompt: &str) -> Option<String> {
    let title = wide(prompt);
    let mut display = [0u16; 260];
    // SAFETY: BROWSEINFOW is a plain C struct; all zeros is a valid value.
    let mut browse: BROWSEINFOW = unsafe { std::mem::zeroed() };
    browse.hwndOwner = std::ptr::null_mut();
    browse.pszDisplayName = display.as_mut_ptr();
    browse.lpszTitle = title.as_ptr();
    browse.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    // SAFETY: `browse`'s pointers are alive for the call.
    let pidl = unsafe { SHBrowseForFolderW(&browse) };
    if pidl.is_null() {
        return None;
    }
    let mut path = [0u16; 260];
    // SAFETY: `pidl` is the item id list Windows just gave us, `path` is a
    // writable MAX_PATH buffer.
    let ok = unsafe { SHGetPathFromIDListW(pidl, path.as_mut_ptr()) };
    // SAFETY: the item id list is ours to free with CoTaskMemFree.
    unsafe {
        CoTaskMemFree(pidl.cast());
    }
    if ok == 0 {
        return None;
    }
    let end = path.iter().position(|&c| c == 0).unwrap_or(0);
    (end > 0).then(|| String::from_utf16_lossy(&path[..end]))
}