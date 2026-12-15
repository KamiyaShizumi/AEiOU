// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs::{self, File, OpenOptions}, io, path::{Path, PathBuf}};
use uuid::Uuid;

pub(crate) struct Destination {
    pub(crate) path: PathBuf,
    _directories: Vec<File>,
}

pub(crate) type FileIdentity = (u64, [u8; 16]);

#[cfg(windows)]
pub(crate) fn file_identity(file: &File) -> io::Result<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    };
    let mut info = FILE_ID_INFO::default();
    let handle = file.as_raw_handle();
    if unsafe { GetFileInformationByHandleEx(handle, FileIdInfo, (&raw mut info).cast(), std::mem::size_of::<FILE_ID_INFO>() as u32) } != 0 {
        return Ok((info.VolumeSerialNumber, info.FileId.Identifier));
    }
    let mut legacy = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(handle, &mut legacy) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u128::from(legacy.nFileIndexHigh) << 32) | u128::from(legacy.nFileIndexLow);
    Ok((legacy.dwVolumeSerialNumber.into(), index.to_le_bytes()))
}

#[cfg(unix)]
pub(crate) fn file_identity(file: &File) -> io::Result<FileIdentity> {
    unix_identity(&file.metadata()?)
}

#[cfg(unix)]
fn unix_identity(metadata: &fs::Metadata) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    Ok((metadata.dev(), u128::from(metadata.ino()).to_le_bytes()))
}

impl Destination {
    pub(crate) fn contains(&self, other: &Self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            let identity = self.identity()?;
            for component in &other._directories {
                if file_identity(component)? == identity { return Ok(true); }
            }
            Ok(false)
        }
        #[cfg(not(windows))]
        { Ok(fs::canonicalize(&other.path)?.starts_with(fs::canonicalize(&self.path)?)) }
    }

    pub(crate) fn identity(&self) -> io::Result<FileIdentity> {
        #[cfg(windows)]
        { file_identity(self._directories.last().ok_or_else(invalid)?) }
        #[cfg(unix)]
        { unix_identity(&fs::symlink_metadata(&self.path)?) }
    }
}

#[cfg(windows)]
impl Destination {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
        use std::path::{Component, Prefix};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        };

        let text = path.to_str().ok_or_else(invalid)?;
        if text.split(['/', '\\']).skip(1).any(|part| !part.is_empty() && !windows_component(part)) {
            return Err(invalid());
        }
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else { return Err(invalid()); };
        if !matches!(prefix.kind(), Prefix::Disk(_)) || parts.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let mut resolved = PathBuf::from(prefix.as_os_str());
        resolved.push(r"\");
        let root: Vec<u16> = resolved.as_os_str().encode_wide().chain(Some(0)).collect();
        // DRIVE_REMOVABLE = 2, DRIVE_FIXED = 3. Exclude network and device namespace paths.
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) { return Err(invalid()); }
        let pin = |path: &Path| -> io::Result<File> {
            let directory = OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)?;
            let metadata = directory.metadata()?;
            if !metadata.is_dir() || crate::platform::is_redirected_directory(&metadata) {
                return Err(invalid());
            }
            Ok(directory)
        };
        let mut directories = vec![pin(&resolved)?];
        for part in parts {
            let Component::Normal(name) = part else { return Err(invalid()); };
            resolved.push(name);
            directories.push(pin(&resolved)?);
        }
        Ok(Self { path: resolved, _directories: directories })
    }
}

#[cfg(not(windows))]
impl Destination {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() { return Err(invalid()); }
        for directory in path.ancestors() {
            let metadata = fs::symlink_metadata(directory)?;
            if !metadata.is_dir() || crate::platform::is_redirected_directory(&metadata) {
                return Err(invalid());
            }
        }
        Ok(Self { path: path.to_owned(), _directories: Vec::new() })
    }
}

fn invalid() -> io::Error { io::Error::from(io::ErrorKind::InvalidInput) }

pub(crate) fn windows_component(name: &str) -> bool {
    if name.is_empty() || name.encode_utf16().count() > 200
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
    {
        return false;
    }
    let base = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|suffix| suffix.chars().count() == 1 &&
                suffix.chars().any(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')))
}

pub(crate) struct Stage {
    pub(crate) pending: PathBuf,
    pub(crate) final_path: PathBuf,
    owned_files: Vec<String>,
    published: bool,
}

impl Stage {
    pub(crate) fn new(root: &Destination, task: Uuid) -> io::Result<Self> {
        let pending = root.path.join(format!(".aeiou-export-{task}"));
        let final_path = root.path.join(format!("AEiOU-Photos-{task}"));
        fs::create_dir(&pending)?;
        Ok(Self { pending, final_path, owned_files: Vec::new(), published: false })
    }

    pub(crate) fn open_original(&mut self, original: &str) -> io::Result<(String, File)> {
        if !windows_component(original) { return Err(invalid()); }
        let (stem, extension) = original.rsplit_once('.').ok_or_else(invalid)?;
        let names = std::iter::once(original.to_owned())
            .chain((2..=101).map(|n| format!("{stem}-{n}.{extension}")));
        for name in names {
            match self.create_file(&name) {
                Ok(file) => return Ok((name, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists))
    }

    pub(crate) fn create_file(&mut self, name: &str) -> io::Result<File> {
        if !windows_component(name) { return Err(invalid()); }
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(self.pending.join(name))?;
        self.owned_files.push(name.to_owned());
        Ok(file)
    }

    pub(crate) fn commit(&mut self) -> io::Result<()> {
        let metadata = fs::symlink_metadata(&self.pending)?;
        if !metadata.is_dir() || crate::platform::is_redirected_directory(&metadata) { return Err(invalid()); }
        crate::photo_preview::publish(&self.pending, &self.final_path)?;
        self.published = true;
        Ok(())
    }

    pub(crate) fn clean(&mut self) -> io::Result<()> {
        if self.published { return Ok(()); }
        let mut failed = false;
        self.owned_files.retain(|name| match fs::remove_file(self.pending.join(name)) {
            Ok(()) => false,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(_) => { failed = true; true }
        });
        if failed { return Err(io::Error::other("export staging could not be removed")); }
        match fs::remove_dir(&self.pending) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) { let _ = self.clean(); }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn rejects_windows_namespace_relative_and_ambiguous_components() {
        for name in ["..", "trail. ", "file:stream.jpg", "CON.mov", "COM¹.jpg", "LPT4.jpg"] {
            assert!(!windows_component(name), "{name}");
        }
        for path in [r"C:relative", r"\\server\share", r"\\?\C:\photos", r"C:\Windows\..\photos", r"C:\.\photos"] {
            assert!(Destination::open(Path::new(path)).is_err(), "{path}");
        }
    }

    #[test]
    #[ignore = "requires a prepared project-local Windows directory junction"]
    fn rejects_an_actual_directory_junction() {
        let path = std::env::var_os("AEIOU_TEST_MEDIA_JUNCTION").expect("prepared directory junction");
        let path = Path::new(&path);
        assert!(crate::platform::is_redirected_directory(&fs::symlink_metadata(path).unwrap()));
        assert!(Destination::open(path).is_err());
    }
}
