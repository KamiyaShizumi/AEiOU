// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs::{File, OpenOptions}, io, path::Path};

pub(super) struct Stage {
    pub(super) file: File,
    #[cfg(not(windows))]
    path: std::path::PathBuf,
}

#[cfg(windows)]
impl Stage {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        };

        let file = OpenOptions::new().read(true).write(true).create_new(true)
            .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let stage = Self { file };
        // Test the filesystem's disposition support before writing any bytes.
        stage.delete_on_close(true)?;
        Ok(stage)
    }

    fn delete_on_close(&self, armed: bool) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_ON_CLOSE,
            FILE_DISPOSITION_INFO_EX, FileDispositionInfoEx, SetFileInformationByHandle,
        };
        let info = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_ON_CLOSE | if armed { FILE_DISPOSITION_FLAG_DELETE } else { 0 },
        };
        // SAFETY: this live handle was opened with DELETE. The buffer has the class's fixed layout.
        if unsafe {
            SetFileInformationByHandle(self.file.as_raw_handle(), FileDispositionInfoEx,
                (&raw const info).cast(), size_of::<FILE_DISPOSITION_INFO_EX>() as u32)
        } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn publish(&self, target: &Path) -> io::Result<()> {
        self.rename(target)?;
        // A termination between these operations can remove the verified file. The handle
        // cannot leave a partial file visible, and an existing target is never replaced.
        self.delete_on_close(false)
    }

    fn rename(&self, target: &Path) -> io::Result<()> {
        use std::{mem::offset_of, os::windows::{ffi::OsStrExt, io::AsRawHandle}};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
        };

        let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = target.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        // Canonicalize the pinned directory only, preserving the final component verbatim.
        let target = std::fs::canonicalize(parent)?.join(name);
        let target_name: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        let offset = offset_of!(FILE_RENAME_INFO, FileName);
        let name_bytes = target_name.len() * size_of::<u16>();
        let buffer_bytes = (offset + name_bytes).max(size_of::<FILE_RENAME_INFO>());
        let mut buffer = vec![0usize; buffer_bytes.div_ceil(size_of::<usize>())];
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: the buffer is aligned for FILE_RENAME_INFO, zero-initialized, and covers
        // the full UTF-16 name. Zero selects no replacement and a null root directory.
        unsafe {
            (*info).FileNameLength = u32::try_from(name_bytes - size_of::<u16>())
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            std::ptr::copy_nonoverlapping(target_name.as_ptr(),
                info.cast::<u8>().add(offset).cast::<u16>(), target_name.len());
            if SetFileInformationByHandle(
                self.file.as_raw_handle(), FileRenameInfo, info.cast(),
                u32::try_from(buffer_bytes).map_err(|_| io::ErrorKind::InvalidInput)?,
            ) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
impl Stage {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(path)?;
        Ok(Self { file, path: path.to_owned() })
    }

    pub(super) fn publish(&self, target: &Path) -> io::Result<()> {
        std::fs::hard_link(&self.path, target)
    }
}

#[cfg(not(windows))]
impl Drop for Stage {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn marked_file_is_removed_even_after_rename_unless_published() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let root = tempfile::tempdir_in(work).unwrap();
        let temporary = root.path().join("original.part");
        let final_path = root.path().join("original.txt");

        let mut stage = Stage::open(&temporary).unwrap();
        stage.file.write_all(b"incomplete").unwrap();
        drop(stage);
        assert!(!temporary.exists());

        let mut stage = Stage::open(&temporary).unwrap();
        stage.file.write_all(b"verified").unwrap();
        stage.rename(&final_path).unwrap();
        drop(stage);
        assert!(!temporary.exists());
        assert!(!final_path.exists());

        let mut stage = Stage::open(&temporary).unwrap();
        stage.file.write_all(b"verified").unwrap();
        stage.publish(&final_path).unwrap();
        drop(stage);
        assert_eq!(fs::read(&final_path).unwrap(), b"verified");
        assert!(!temporary.exists());

        let mut stage = Stage::open(&temporary).unwrap();
        stage.file.write_all(b"other").unwrap();
        assert!(stage.publish(&final_path).is_err());
        drop(stage);
        assert_eq!(fs::read(&final_path).unwrap(), b"verified");
        assert!(!temporary.exists());
    }
}
