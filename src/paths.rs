use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn compiler(sdk: &Path) -> PathBuf {
    sdk.join("Tools/BinaryAssetBuilderRA3.exe")
}

pub fn make_big(sdk: &Path) -> PathBuf {
    sdk.join("Tools/make-big.exe")
}

pub fn compiler_command(executable: &Path) -> io::Result<Command> {
    if !executable.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Compiler missing at {}.", executable.display()),
        ));
    }
    #[allow(unused_mut)]
    let mut command = Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command)
}

pub fn sdk_root() -> io::Result<PathBuf> {
    env::current_exe().and_then(|path| {
        path.parent()
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("Could not locate the SDK folder."))
    })
}

pub fn game_data() -> Option<PathBuf> {
    platform::game_setting("Install Dir")
        .and_then(|install| find_data(install.into()))
        .or_else(|| {
            env::var_os("ProgramFiles(x86)").and_then(|directory| {
                find_data(
                    PathBuf::from(directory)
                        .join("Steam/steamapps/common/Command and Conquer Red Alert 3"),
                )
            })
        })
}

fn find_data(install: PathBuf) -> Option<PathBuf> {
    let data = install.join("Data");
    data.is_dir().then_some(data)
}

pub fn game_executable(data: Option<&Path>) -> Option<PathBuf> {
    let in_install = |data: &Path| {
        let executable = data.parent()?.join("RA3.exe");
        executable.is_file().then_some(executable)
    };
    data.and_then(in_install)
        .or_else(|| game_data().as_deref().and_then(in_install))
}

pub fn mods_install() -> io::Result<PathBuf> {
    let user_data = platform::game_setting("UserDataLeafName")
        .filter(|value| super::build::is_folder_name(value))
        .unwrap_or_else(|| "Red Alert 3".into());
    Ok(platform::documents()?.join(user_data).join("Mods"))
}

#[cfg(windows)]
mod platform {
    use std::ffi::{OsString, c_void};
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY,
        RRF_SUBKEY_WOW6464KEY, RegGetValueW,
    };
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};

    pub fn documents() -> io::Result<PathBuf> {
        let mut path = null_mut();
        // The shell allocates a NUL-terminated UTF-16 string for the current user's Documents.
        let status = unsafe { SHGetKnownFolderPath(&FOLDERID_Documents, 0, null_mut(), &mut path) };
        if status < 0 || path.is_null() {
            // The shell requires the caller to free any returned pointer even on failure.
            unsafe { CoTaskMemFree(path.cast()) };
            return Err(io::Error::other(format!(
                "Could not locate the Windows Documents folder (0x{status:08x})."
            )));
        }
        // The pointer is non-null and owned until CoTaskMemFree below.
        let directory = unsafe {
            let len = (0..).find(|&index| *path.add(index) == 0).unwrap();
            let directory = OsString::from_wide(std::slice::from_raw_parts(path, len));
            CoTaskMemFree(path.cast());
            directory
        };
        Ok(directory.into())
    }

    pub fn game_setting(name: &str) -> Option<OsString> {
        let key = wide(r"SOFTWARE\Electronic Arts\Electronic Arts\Red Alert 3");
        let name = wide(name);
        [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY]
            .into_iter()
            .find_map(|view| {
                let mut value = vec![0u16; 32768];
                let mut bytes = (value.len() * size_of::<u16>()) as u32;
                // Both registry arguments are NUL-terminated and the output length is in bytes.
                let status = unsafe {
                    RegGetValueW(
                        HKEY_LOCAL_MACHINE,
                        key.as_ptr(),
                        name.as_ptr(),
                        view | RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                        null_mut(),
                        value.as_mut_ptr().cast::<c_void>(),
                        &mut bytes,
                    )
                };
                let length = value.iter().position(|&unit| unit == 0)?;
                (status == 0 && length != 0).then(|| OsString::from_wide(&value[..length]))
            })
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain([0]).collect()
    }
}

#[cfg(not(windows))]
mod platform {
    use std::{env, ffi::OsString, io, path::PathBuf};

    pub fn documents() -> io::Result<PathBuf> {
        env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Documents"))
            .ok_or_else(|| io::Error::other("Could not locate the Documents folder."))
    }

    pub fn game_setting(_: &str) -> Option<OsString> {
        None
    }
}
