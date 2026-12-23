//! A stand-in for Microsoft's `windows-link` crate (MIT OR Apache-2.0).
//!
//! The original links each Windows function with `raw-dylib`. On the GNU toolchain that needs
//! `dlltool` plus an assembler, and Rust ships no assembler. The GNU toolchain does ship ready
//! import libraries, so this version links those. On the MSVC toolchain it does the same as the
//! original. Delete this folder and the `[patch.crates-io]` entry if you build with MSVC only.
#![no_std]

#[cfg(all(windows, target_env = "gnu"))]
mod import_libraries {
    #[link(name = "ws2_32")]
    #[link(name = "ntdll")]
    #[link(name = "bcrypt")]
    #[link(name = "advapi32")]
    #[link(name = "user32")]
    #[link(name = "shell32")]
    #[link(name = "ole32")]
    #[link(name = "secur32")]
    #[link(name = "crypt32")]
    #[link(name = "oleaut32")]
    #[link(name = "rpcrt4")]
    #[link(name = "combase")]
    #[link(name = "ncrypt")]
    #[link(name = "synchronization")]
    #[link(name = "kernel32")]
    extern "system" {}
}

#[cfg(any(not(windows), target_env = "gnu"))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}

#[cfg(all(windows, not(target_env = "gnu")))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}
