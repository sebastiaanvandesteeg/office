//! The same stand-in as `vendor/windows-link-0.2`, for the newer version of `windows-link`.
//! Read the comment there.
#![no_std]

#[cfg(all(windows, target_env = "gnu"))]
mod import_libraries {
    #[link(name = "ws2_32")]
    #[link(name = "ntdll")]
    #[link(name = "bcrypt")]
    #[link(name = "advapi32")]
    #[link(name = "synchronization")]
    #[link(name = "kernel32")]
    unsafe extern "system" {}
}

#[cfg(any(not(windows), target_env = "gnu"))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $name:ident($($params:tt)*) $(-> $ret:ty)?) => (
        unsafe extern $abi {
            $(#[link_name=$link_name])?
            pub fn $name($($params)*) $(-> $ret)?;
        }
        #[allow(non_camel_case_types)]
        pub type $name = unsafe extern $abi fn($($params)*) $(-> $ret)?;
    )
}

#[cfg(all(windows, not(target_env = "gnu")))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $name:ident($($params:tt)*) $(-> $ret:ty)?) => (
        #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
        unsafe extern $abi {
            $(#[link_name=$link_name])?
            pub fn $name($($params)*) $(-> $ret)?;
        }
        #[allow(non_camel_case_types)]
        pub type $name = unsafe extern $abi fn($($params)*) $(-> $ret)?;
    )
}
