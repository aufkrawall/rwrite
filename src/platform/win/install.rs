//! What only the setup needs from Windows.

#![expect(unsafe_code, reason = "shell functions have no safe interface")]

use std::path::{Path, PathBuf};

use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile},
        UI::Shell::{
            FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_ProgramFiles, FOLDERID_Programs,
            FOLDERID_PublicDesktop, FOLDERID_UserProgramFiles, IShellLinkW, KF_FLAG_DONT_VERIFY,
            SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

use super::dialogs::start_com;

/// The folders for programs, for the start menu and for the desktop.
pub struct Folders {
    pub programs: PathBuf,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
}

fn known(id: &GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    // SAFETY: the returned string ends with a zero. It is copied, and then freed once.
    unsafe {
        let name = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = std::ffi::OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Some(path.into())
    }
}

pub fn install_folders(all_users: bool) -> Option<Folders> {
    let [programs, start_menu, desktop] = if all_users {
        [
            &FOLDERID_ProgramFiles,
            &FOLDERID_CommonPrograms,
            &FOLDERID_PublicDesktop,
        ]
    } else {
        [
            &FOLDERID_UserProgramFiles,
            &FOLDERID_Programs,
            &FOLDERID_Desktop,
        ]
    };
    Some(Folders {
        programs: known(programs)?,
        start_menu: known(start_menu)?,
        desktop: known(desktop)?,
    })
}

pub fn write_shortcut(path: &Path, target: &Path, description: &str) -> std::io::Result<()> {
    start_com();
    // SAFETY: COM is ready, the methods belong to live objects, and the strings live until the
    // calls return.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.SetDescription(&HSTRING::from(description))?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(path), true)?;
    }
    Ok(())
}

/// Makes Explorer read the types of files again.
pub fn file_types_changed() {
    // SAFETY: this event has no parameters.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
