use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog,
    IFileDialog, IShellItem, ITaskbarList3, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    TBPF_NOPROGRESS, TaskbarList,
};
use windows::core::{HRESULT, PCWSTR, w};

pub fn pick_folder(frame: &eframe::Frame, initial: &Path) -> io::Result<Option<PathBuf>> {
    with_window(frame, |owner| unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("Choose a map folder"))?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS)?;
        show(owner, &dialog, Some(initial))
    })
}

pub fn save_build_log(frame: &eframe::Frame, source: &Path) -> io::Result<Option<PathBuf>> {
    with_window(frame, |owner| unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("Save Build Log"))?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
        dialog.SetDefaultExtension(w!("log"))?;
        let name: Vec<u16> = source
            .file_name()
            .unwrap_or_default()
            .encode_wide()
            .chain([0])
            .collect();
        dialog.SetFileName(PCWSTR(name.as_ptr()))?;
        show(owner, &dialog, None)
    })
}

pub fn taskbar_progress(frame: &eframe::Frame, step: Option<u8>) {
    let _ = with_window(frame, |window| unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        match step {
            Some(step) => taskbar.SetProgressValue(
                window,
                u64::from(step),
                u64::from(crate::build::BUILD_STEP_COUNT),
            ),
            None => taskbar.SetProgressState(window, TBPF_NOPROGRESS),
        }
    });
}

fn with_window<T>(
    frame: &eframe::Frame,
    action: impl FnOnce(HWND) -> windows::core::Result<T>,
) -> io::Result<T> {
    let handle = frame.window_handle().map_err(io::Error::other)?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other(
            "Could not find the Rust Mod Studio window.",
        ));
    };
    // The frame owns the window and remains alive throughout the call.
    let owner = HWND(handle.hwnd.get() as _);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(io::Error::other)?;
        let result = action(owner).map_err(io::Error::other);
        CoUninitialize();
        result
    }
}

unsafe fn show(
    owner: HWND,
    dialog: &IFileDialog,
    initial: Option<&Path>,
) -> windows::core::Result<Option<PathBuf>> {
    unsafe {
        if let Some(initial) = initial {
            let path: Vec<u16> = initial.as_os_str().encode_wide().chain([0]).collect();
            if let Ok(folder) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None)
            {
                dialog.SetFolder(&folder)?;
            }
        }
        if let Err(error) = dialog.Show(Some(owner)) {
            return if error.code() == HRESULT::from_win32(1223) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let selected = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(selected.into()))
    }
}
