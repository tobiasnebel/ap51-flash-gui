#[cfg(target_os = "linux")]
#[path = "platform-linux.rs"]
mod implementation;
#[cfg(windows)]
#[path = "platform-win.rs"]
mod implementation;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("This application supports Windows and Linux.");

pub use implementation::*;
