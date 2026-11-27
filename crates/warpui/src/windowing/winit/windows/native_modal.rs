use std::thread;

use warp_errors::report_error;
use windows::Win32::Foundation::{FreeLibrary, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SIZE_TO_CONTENT, TD_WARNING_ICON,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::core::{Error, HRESULT, PCWSTR, s, w};
use windows_core::BOOL;
use winit::event_loop::EventLoopProxy;

use crate::modals::{AlertDialog, ModalId};
use crate::windowing::winit::CustomEvent;

const FIRST_BUTTON_ID: i32 = 100;

pub(crate) fn show(id: ModalId, modal: AlertDialog, proxy: EventLoopProxy<CustomEvent>) {
    let Some(cancel_index) = modal.buttons.len().checked_sub(1) else {
        report_error!("Cannot display a native modal without buttons");
        return;
    };
    // The owner belongs to the UI thread; capture it before moving the dialog to its worker.
    let owner = unsafe { GetActiveWindow() }.0 as usize;
    let worker_proxy = proxy.clone();
    let result = thread::Builder::new()
        .name("Native Modal".to_owned())
        .spawn(move || {
            let selected = match show_blocking(owner, &modal) {
                Ok(button_id) => response_index(button_id, modal.buttons.len()),
                Err(error) => {
                    report_error!(anyhow::Error::new(error));
                    cancel_index
                }
            };
            let _ = worker_proxy.send_event(CustomEvent::NativePlatformModalResponse {
                id,
                button_index: selected,
            });
        });
    if let Err(error) = result {
        report_error!(anyhow::Error::new(error));
        let _ = proxy.send_event(CustomEvent::NativePlatformModalResponse {
            id,
            button_index: cancel_index,
        });
    }
}

fn show_blocking(owner: usize, modal: &AlertDialog) -> windows::core::Result<i32> {
    let message = wide(&modal.message_text);
    let detail = wide(&modal.info_text);
    let titles = modal.buttons.iter().map(|title| wide(title)).collect::<Vec<_>>();
    let buttons = titles
        .iter()
        .enumerate()
        .map(|(index, title)| TASKDIALOG_BUTTON {
            nButtonID: FIRST_BUTTON_ID + index as i32,
            pszButtonText: PCWSTR(title.as_ptr()),
        })
        .collect::<Vec<_>>();
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: HWND(owner as *mut _),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW | TDF_SIZE_TO_CONTENT,
        pszWindowTitle: w!("Kikito Terminal"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_WARNING_ICON },
        pszMainInstruction: if modal.info_text.is_empty() { PCWSTR::null() } else { PCWSTR(message.as_ptr()) },
        pszContent: if modal.info_text.is_empty() { PCWSTR(message.as_ptr()) } else { PCWSTR(detail.as_ptr()) },
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: FIRST_BUTTON_ID,
        ..Default::default()
    };
    let mut selected = 0;
    type ShowDialog = unsafe extern "system" fn(
        *const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL,
    ) -> HRESULT;
    // Resolve lazily so consumers without a v6 manifest can still start and cancel safely.
    let library = unsafe { LoadLibraryW(w!("comctl32.dll"))? };
    let result = match unsafe { GetProcAddress(library, s!("TaskDialogIndirect")) } {
        Some(address) => {
            // The signature matches the Windows SDK; all buffers outlive this synchronous call.
            let show: ShowDialog = unsafe { std::mem::transmute(address) };
            unsafe { show(&config, &mut selected, std::ptr::null_mut(), std::ptr::null_mut()) }.ok()
        }
        None => Err(Error::from_thread()),
    };
    let _ = unsafe { FreeLibrary(library) };
    result?;
    Ok(selected)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn response_index(button_id: i32, count: usize) -> usize {
    button_id
        .checked_sub(FIRST_BUTTON_ID)
        .and_then(|index| usize::try_from(index).ok())
        .filter(|index| *index < count)
        .unwrap_or_else(|| count.saturating_sub(1))
}

#[cfg(test)]
#[path = "native_modal_tests.rs"]
mod tests;
