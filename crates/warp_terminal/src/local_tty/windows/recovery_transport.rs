use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};

use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::{PCWSTR, w};

pub(super) struct RestrictedPipe {
    file: File,
}

impl RestrictedPipe {
    pub fn create(name: &str) -> io::Result<Self> {
        if !name.starts_with(r"\\.\pipe\") || name.contains('\0') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid named pipe path"));
        }
        let name: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:P(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(to_io_error)?;
        }

        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
                0,
                Some(&attributes),
            )
        };
        let error = handle.is_invalid().then(io::Error::last_os_error);
        unsafe {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        if let Some(error) = error {
            return Err(error);
        }

        Ok(Self {
            file: unsafe { File::from_raw_handle(handle.0) },
        })
    }

    pub fn connect(&mut self) -> io::Result<()> {
        let handle = windows::Win32::Foundation::HANDLE(self.file.as_raw_handle());
        match unsafe { ConnectNamedPipe(handle, None) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            Err(error) => Err(to_io_error(error)),
        }
    }

    pub fn disconnect(&mut self) -> io::Result<()> {
        let handle = windows::Win32::Foundation::HANDLE(self.file.as_raw_handle());
        unsafe { DisconnectNamedPipe(handle) }.map_err(to_io_error)
    }
}

impl Read for RestrictedPipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl Write for RestrictedPipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn to_io_error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xffff)
}

#[cfg(test)]
#[path = "recovery_transport_tests.rs"]
mod tests;
