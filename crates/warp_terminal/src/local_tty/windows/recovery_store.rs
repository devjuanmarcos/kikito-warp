use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use rand::RngCore;
use rand::rngs::OsRng;
use windows::Win32::Foundation::{GENERIC_READ, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileDispositionInfo, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    SetFileInformationByHandle,
};
use windows::core::PCWSTR;

const MAX_PLAINTEXT: usize = 1024 * 1024;
const MAX_CIPHERTEXT: u64 = 2 * 1024 * 1024;

pub(super) struct RecoveryStore {
    directory: PathBuf,
}

impl RecoveryStore {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub fn put(&self, key: &str, plaintext: &[u8]) -> io::Result<()> {
        let path = self.path(key)?;
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let encrypted = crypt(plaintext, true)?;
        fs::create_dir_all(&self.directory)?;
        let mut random = [0; 16];
        OsRng.try_fill_bytes(&mut random).map_err(io::Error::other)?;
        let temporary = self.directory.join(format!(".{}.tmp", uuid::Uuid::from_bytes(random).simple()));
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        let result = (|| {
            file.write_all(&encrypted)?;
            file.sync_all()?;
            drop(file);
            move_without_replacement(&temporary, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    pub fn get(&self, key: &str) -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(self.path(key)?)?;
        read_protected(&mut file)
    }

    pub fn remove_if(&self, key: &str, matches: impl FnOnce(&[u8]) -> io::Result<bool>) -> io::Result<bool> {
        let mut file = match OpenOptions::new()
            .read(true)
            .access_mode(GENERIC_READ.0 | DELETE.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(self.path(key)?)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if !matches(&read_protected(&mut file)?)? {
            return Ok(false);
        }
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        unsafe {
            SetFileInformationByHandle(
                HANDLE(file.as_raw_handle()),
                FileDispositionInfo,
                (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .map_err(io::Error::other)?;
        Ok(true)
    }

    fn path(&self, key: &str) -> io::Result<PathBuf> {
        if key.is_empty() || key.len() > 128 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(self.directory.join(format!("{key}.session")))
    }
}

fn read_protected(file: &mut fs::File) -> io::Result<Vec<u8>> {
        let len = file.metadata()?.len();
        if len > MAX_CIPHERTEXT {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        let mut encrypted = Vec::new();
        encrypted.try_reserve_exact(len as usize).map_err(io::Error::other)?;
        encrypted.resize(len as usize, 0);
        file.read_exact(&mut encrypted)?;
        let mut extra = [0];
        if file.read(&mut extra)? != 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        let plaintext = crypt(&encrypted, false)?;
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(plaintext)
}

fn crypt(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input.len()).map_err(io::Error::other)?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if encrypt {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        }
        .map_err(io::Error::other)?;
        let result = (|| {
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(output.cbData as usize).map_err(io::Error::other)?;
            if output.cbData != 0 {
                bytes.extend_from_slice(std::slice::from_raw_parts(output.pbData, output.cbData as usize));
            }
            Ok(bytes)
        })();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        result
    }
}

fn move_without_replacement(from: &Path, to: &Path) -> io::Result<()> {
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_WRITE_THROUGH) }
        .map_err(|error| {
            let code = error.code().0 as u32;
            if code & 0xffff_0000 == 0x8007_0000 {
                io::Error::from_raw_os_error((code & 0xffff) as i32)
            } else {
                io::Error::other(error)
            }
        })
}

#[cfg(test)]
#[path = "recovery_store_tests.rs"]
mod tests;
