use std::path::Path;

#[cfg(target_os = "windows")]
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_EARLYFAILURE,
        FOFX_RECYCLEONDELETE, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    };

    let abs = std::path::absolute(path).map_err(|e| format!("resolve trash path: {e}"))?;
    let mut wide: Vec<_> = abs.as_os_str().encode_wide().collect();
    if wide.is_empty() || wide.contains(&0) {
        return Err("invalid path for recycle bin".into());
    }
    wide.push(0);

    // Use IFileOperation's explicit recycle flag rather than a legacy
    // SHFileOperation delete with best-effort undo.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|e| format!("initialize recycle bin operation: {e}"))?;
    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _guard = ComGuard;

    let recycle = || -> windows::core::Result<bool> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING,
            )?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        }
    };
    match recycle().map_err(|e| format!("recycle bin operation failed: {e}"))? {
        true => Ok(()),
        false => Err("recycle bin operation was cancelled".into()),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn move_to_trash(_path: &Path) -> Result<(), String> {
    Err("recycle bin is only supported on Windows".into())
}
