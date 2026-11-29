use crate::ae;

pub(crate) fn japanese(input: ae::InData) -> bool {
    if input.is_premiere() {
        premiere_language().is_some_and(|language| language.starts_with("ja"))
    } else {
        ae::pf::suites::App::new()
            .and_then(|suite| suite.language())
            .is_ok_and(|language| language.starts_with("ja"))
    }
}

#[cfg(windows)]
fn premiere_language() -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null_mut, read_unaligned};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::core::w;

    // PF_InData.version は効果 API の版。設定を保存するキーには実行中の製品の版を使う。
    let path = std::env::current_exe().ok()?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), null_mut()) };
    if size == 0 {
        return None;
    }
    let mut buffer = vec![0_u8; size as usize];
    let mut data = null_mut();
    let mut length = 0;
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) } == 0
        || unsafe { VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut data, &mut length) } == 0
        || data.is_null()
        || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }
    let version = unsafe { read_unaligned(data.cast::<VS_FIXEDFILEINFO>()) };
    let major = version.dwProductVersionMS >> 16;
    let key: Vec<u16> = format!("Software\\Adobe\\Premiere Pro\\{major}.0")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut language = [0_u16; 16];
    let mut size = std::mem::size_of_val(&language) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            w!("Language"),
            RRF_RT_REG_SZ,
            null_mut(),
            language.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 {
        return None;
    }
    let end = language.iter().position(|&unit| unit == 0)?;
    String::from_utf16(&language[..end]).ok()
}

#[cfg(target_os = "macos")]
fn premiere_language() -> Option<String> {
    use objc2_core_foundation::{CFBundle, CFPreferencesCopyAppValue, CFString};

    let bundle = CFBundle::main_bundle()?;
    let version = bundle
        .value_for_info_dictionary_key(Some(&CFString::from_str("CFBundleShortVersionString")))?;
    let version = version.downcast_ref::<CFString>()?.to_string();
    let major = version.split('.').next()?.parse::<u32>().ok()?;
    let domain = CFString::from_str(&format!("com.Adobe.Premiere Pro.{major}.0"));
    let language = CFPreferencesCopyAppValue(&CFString::from_str("Language"), &domain)?;
    Some(language.downcast_ref::<CFString>()?.to_string())
}
