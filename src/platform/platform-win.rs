use std::os::windows::process::CommandExt;
use std::{
    io, mem,
    process::{Child, Command},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub const CLI_NAME: &str = "ap51-flash.exe";

pub fn check_privileges() -> Result<(), String> {
    let mut token = std::ptr::null_mut();
    // SAFETY: All pointers refer to correctly sized, initialized local storage.
    // The acquired token handle is closed on every path after acquisition.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(format!(
                "Failed to check administrator privileges: {}",
                io::Error::last_os_error()
            ));
        }
        let mut elevation: TOKEN_ELEVATION = mem::zeroed();
        let mut size = 0;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        let error = io::Error::last_os_error();
        CloseHandle(token);
        if result == 0 {
            return Err(format!("Failed to check administrator privileges: {error}"));
        }
        if elevation.TokenIsElevated == 0 {
            return Err("Please start the GUI using \"Run as administrator\". ap51-flash requires access to the network interface.".into());
        }
    }
    Ok(())
}

pub fn configure_command(command: &mut Command) {
    // Avoid a console window for the wrapped CLI, including in release builds.
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}

pub fn dependency_hint() -> &'static str {
    "Check that Npcap is installed and compatible with your ap51-flash binary. Current upstream binaries use Npcap."
}

pub fn request_stop(child: &mut Child) -> io::Result<()> {
    // A hidden Windows console process has no portable SIGTERM equivalent.
    child.kill()
}
