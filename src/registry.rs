//! Small values in the registry of Windows, in the part of the user who is signed in.

#[cfg(windows)]
mod calls {
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn RegSetKeyValueW(
            key: isize,
            path: *const u16,
            name: *const u16,
            kind: u32,
            data: *const c_void,
            size: u32,
        ) -> i32;
        pub fn RegGetValueW(
            key: isize,
            path: *const u16,
            name: *const u16,
            kinds: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
        pub fn RegDeleteKeyValueW(key: isize, path: *const u16, name: *const u16) -> i32;
    }
    pub const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    pub const TEXT: u32 = 1;
    pub const ANY_KIND: u32 = 0xffff;
    pub const NOT_FOUND: i32 = 2;
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
fn result(code: i32) -> Result<(), String> {
    if code == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(code).to_string()) }
}

#[cfg(windows)]
pub fn write(path: &str, name: &str, value: &str) -> Result<(), String> {
    let (path, name, value) = (wide(path), wide(name), wide(value));
    // SAFETY: all texts end with a zero and live until the call returns. The size is in bytes.
    result(unsafe {
        calls::RegSetKeyValueW(
            calls::CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            calls::TEXT,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    })
}

/// The bytes of a value of any kind. None when it is not there.
#[cfg(windows)]
pub fn bytes(path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (wide(path), wide(name));
    let mut data = vec![0_u8; 8192];
    let mut size = data.len() as u32;
    // SAFETY: both names end with a zero, and `size` is the room in `data`. All live until the call returns.
    let code = unsafe {
        calls::RegGetValueW(
            calls::CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            calls::ANY_KIND,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    data.truncate(size as usize);
    (code == 0).then_some(data)
}

/// Removes a value. A value that is not there is no problem.
#[cfg(windows)]
pub fn remove(path: &str, name: &str) -> Result<(), String> {
    let (path, name) = (wide(path), wide(name));
    // SAFETY: both texts end with a zero and live until the call returns.
    match unsafe { calls::RegDeleteKeyValueW(calls::CURRENT_USER, path.as_ptr(), name.as_ptr()) } {
        calls::NOT_FOUND => Ok(()),
        code => result(code),
    }
}

#[cfg(not(windows))]
const NO_REGISTRY: &str = "This works only on Windows.";

#[cfg(not(windows))]
pub fn write(_path: &str, _name: &str, _value: &str) -> Result<(), String> {
    Err(NO_REGISTRY.into())
}

#[cfg(not(windows))]
pub fn bytes(_path: &str, _name: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(not(windows))]
pub fn remove(_path: &str, _name: &str) -> Result<(), String> {
    Err(NO_REGISTRY.into())
}

pub fn text(path: &str, name: &str) -> Option<String> {
    let bytes = bytes(path, name)?;
    let units: Vec<u16> = bytes.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
}
