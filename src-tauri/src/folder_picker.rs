// SPDX-License-Identifier: GPL-3.0-or-later

use std::{io, path::{Path, PathBuf}};
use tauri::WebviewWindow;

enum Picker<'a> { ExportFolder, ScanFolder, BrowseFolder, OpenHeic, OpenHeicBatch(usize), SaveBackup(&'a str), SavePng(&'a str), SaveReport, SaveDiagnostics, SaveDevice(&'a str) }

pub(crate) fn choose(
    owner: &WebviewWindow, start: Option<&Path>, simplified_chinese: bool,
) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, simplified_chinese, Picker::ExportFolder)
}

pub(crate) fn choose_scan(
    owner: &WebviewWindow, start: Option<&Path>, simplified_chinese: bool,
) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, simplified_chinese, Picker::ScanFolder)
}

pub(crate) fn save_file(
    owner: &WebviewWindow, start: Option<&Path>, simplified_chinese: bool, name: &str,
) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, simplified_chinese, Picker::SaveBackup(name))
}

pub(crate) fn browse_folder(owner: &WebviewWindow, start: Option<&Path>, chinese: bool) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::BrowseFolder)
}

pub(crate) fn open_heic(owner: &WebviewWindow, start: Option<&Path>, chinese: bool) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::OpenHeic)
}

pub(crate) fn open_heic_batch(owner: &WebviewWindow, start: Option<&Path>, chinese: bool, limit: usize) -> io::Result<Option<Vec<PathBuf>>> {
    choose_paths(owner, start, chinese, Picker::OpenHeicBatch(limit))
}

pub(crate) fn save_png(owner: &WebviewWindow, start: Option<&Path>, chinese: bool, name: &str) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::SavePng(name))
}

pub(crate) fn save_directory_report(owner: &WebviewWindow, start: Option<&Path>, chinese: bool) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::SaveReport)
}

pub(crate) fn save_diagnostic_report(owner: &WebviewWindow, start: Option<&Path>, chinese: bool) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::SaveDiagnostics)
}

pub(crate) fn save_device_file(owner: &WebviewWindow, start: Option<&Path>, chinese: bool, name: &str) -> io::Result<Option<PathBuf>> {
    choose_path(owner, start, chinese, Picker::SaveDevice(name))
}

fn choose_path(owner: &WebviewWindow, start: Option<&Path>, chinese: bool, picker: Picker<'_>) -> io::Result<Option<PathBuf>> {
    choose_paths(owner, start, chinese, picker).map(|answer| answer.and_then(|mut paths| paths.pop()))
}

#[cfg(windows)]
fn choose_paths(
    owner: &WebviewWindow, start: Option<&Path>, simplified_chinese: bool, picker: Picker<'_>,
) -> io::Result<Option<Vec<PathBuf>>> {
    use std::{ffi::{OsStr, OsString, c_void}, os::windows::ffi::{OsStrExt, OsStringExt}};
    use windows::{
        Win32::{
            Foundation::ERROR_CANCELLED,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS,
                FOS_FILEMUSTEXIST, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog,
                IFileDialog, IFileOpenDialog, IShellItem,
                SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
            },
        },
        core::{Interface, PCWSTR, w},
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() } }
    }
    let hwnd = owner.hwnd().map_err(io::Error::other)?;
    let (title, accept) = match (simplified_chinese, &picker) {
        (true, Picker::ScanFolder) => (w!("AEiOU 选择要检查的文件夹"), w!("选择文件夹")),
        (true, Picker::ExportFolder) => (w!("AEiOU 选择导出文件夹"), w!("选择文件夹")),
        (true, Picker::SaveBackup(_)) => (w!("AEiOU 保存备份文件"), w!("保存新文件")),
        (true, Picker::BrowseFolder) => (w!("AEiOU 选择要浏览的文件夹"), w!("选择文件夹")),
        (true, Picker::OpenHeicBatch(_)) => (w!("AEiOU 选择 HEIC 图像"), w!("选择图像")),
        (true, Picker::OpenHeic) => (w!("AEiOU 选择 HEIC 图像"), w!("选择图像")),
        (true, Picker::SavePng(_)) => (w!("AEiOU 保存 PNG 图像"), w!("保存新文件")),
        (true, Picker::SaveDevice(_)) => (w!("AEiOU 保存设备文件"), w!("保存新文件")),
        (true, Picker::SaveDiagnostics) => (w!("AEiOU 保存脱敏诊断报告"), w!("保存新文件")),
        (true, Picker::SaveReport) => (w!("AEiOU 保存目录清单"), w!("保存新文件")),
        (false, Picker::ScanFolder) => (w!("AEiOU Select Folder to Scan"), w!("Select Folder")),
        (false, Picker::ExportFolder) => (w!("AEiOU Select Export Folder"), w!("Select Folder")),
        (false, Picker::SaveBackup(_)) => (w!("AEiOU Save Backup File"), w!("Save New File")),
        (false, Picker::BrowseFolder) => (w!("AEiOU Choose Folder to Browse"), w!("Select Folder")),
        (false, Picker::OpenHeicBatch(_)) => (w!("AEiOU Select HEIC Images"), w!("Select Images")),
        (false, Picker::OpenHeic) => (w!("AEiOU Choose HEIC Image"), w!("Select Image")),
        (false, Picker::SavePng(_)) => (w!("AEiOU Save PNG Image"), w!("Save New File")),
        (false, Picker::SaveDevice(_)) => (w!("AEiOU Save Device File"), w!("Save New File")),
        (false, Picker::SaveDiagnostics) => (w!("AEiOU Save Redacted Diagnostics"), w!("Save New File")),
        (false, Picker::SaveReport) => (w!("AEiOU Save Folder Inventory"), w!("Save New File")),
    };
    // The dialog and its shell item stay on the owning window's STA.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(io::Error::other)?;
        let _apartment = Apartment;
        let saving = matches!(picker, Picker::SaveBackup(_) | Picker::SavePng(_) | Picker::SaveReport | Picker::SaveDiagnostics | Picker::SaveDevice(_));
        let class = if saving { &FileSaveDialog } else { &FileOpenDialog };
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)
            .map_err(io::Error::other)?;
        let flags = dialog.GetOptions().map_err(io::Error::other)?;
        let flags = match picker {
            Picker::SaveBackup(_) | Picker::SavePng(_) | Picker::SaveReport | Picker::SaveDiagnostics | Picker::SaveDevice(_) => flags & !FOS_OVERWRITEPROMPT,
            Picker::OpenHeic => flags | FOS_FILEMUSTEXIST,
            Picker::OpenHeicBatch(_) => flags | FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT,
            _ => flags | FOS_PICKFOLDERS,
        };
        dialog.SetOptions(flags | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST
            | FOS_DONTADDTORECENT | FOS_NOCHANGEDIR | FOS_NODEREFERENCELINKS).map_err(io::Error::other)?;
        dialog.SetTitle(title).map_err(io::Error::other)?;
        dialog.SetOkButtonLabel(accept).map_err(io::Error::other)?;
        if let Some(start) = start {
            let wide: Vec<u16> = start.as_os_str().encode_wide().chain(Some(0)).collect();
            let folder: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .map_err(io::Error::other)?;
            dialog.SetFolder(&folder).map_err(io::Error::other)?;
        }
        let name = match picker {
            Picker::SaveBackup(name) | Picker::SavePng(name) | Picker::SaveDevice(name) => Some(name),
            Picker::SaveReport => Some("AEiOU-directory-report.json"),
            Picker::SaveDiagnostics => Some("AEiOU-diagnostics.txt"),
            _ => None,
        };
        if let Some(name) = name {
            let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
            dialog.SetFileName(PCWSTR(wide.as_ptr())).map_err(io::Error::other)?;
        }
        let suffix = match picker {
            Picker::SavePng(_) => Some(w!("png")),
            Picker::SaveReport => Some(w!("json")),
            Picker::SaveDiagnostics => Some(w!("txt")),
            _ => None,
        };
        if let Some(suffix) = suffix {
            dialog.SetDefaultExtension(suffix).map_err(io::Error::other)?;
        }
        match dialog.Show(Some(hwnd)) {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            Err(error) => return Err(io::Error::other(error)),
        }
        let item_path = |item: IShellItem| -> io::Result<PathBuf> {
            let path = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(io::Error::other)?;
            if path.is_null() { return Err(io::ErrorKind::InvalidData.into()); }
            let selected = PathBuf::from(OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.0.cast::<c_void>()));
            Ok(selected)
        };
        if let Picker::OpenHeicBatch(limit) = picker {
            let files = dialog.cast::<IFileOpenDialog>().map_err(io::Error::other)?
                .GetResults().map_err(io::Error::other)?;
            let count = files.GetCount().map_err(io::Error::other)?;
            if count == 0 || count as usize > limit { return Err(io::ErrorKind::InvalidInput.into()); }
            let paths = (0..count).map(|index| item_path(files.GetItemAt(index).map_err(io::Error::other)?))
                .collect::<io::Result<Vec<_>>>()?;
            return Ok(Some(paths));
        }
        let selected = item_path(dialog.GetResult().map_err(io::Error::other)?)?;
        Ok(Some(vec![selected]))
    }
}

#[cfg(not(windows))]
fn choose_paths(_: &WebviewWindow, _: Option<&Path>, _: bool, _: Picker<'_>) -> io::Result<Option<Vec<PathBuf>>> {
    Err(io::ErrorKind::Unsupported.into())
}
