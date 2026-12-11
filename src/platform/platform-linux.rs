use std::{
    io,
    process::{Child, Command},
};

pub const CLI_NAME: &str = "ap51-flash";

pub fn check_privileges() -> Result<(), String> {
    // SAFETY: geteuid has no arguments or memory safety preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return Ok(());
    }
    // Accept a privileged process with both required effective capabilities.
    let capabilities = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("CapEff:")
                    .and_then(|value| u64::from_str_radix(value.trim(), 16).ok())
            })
        });
    let required = (1_u64 << 12) | (1_u64 << 13); // CAP_NET_ADMIN | CAP_NET_RAW
    if capabilities.is_some_and(|caps| caps & required == required) {
        return Ok(());
    }
    Err("Bitte die GUI mit Root-Rechten starten. ap51-flash benötigt direkten Zugriff auf die Netzwerkschnittstelle.".into())
}

pub fn configure_command(_command: &mut Command) {}

pub fn dependency_hint() -> &'static str {
    "Prüfe Ausführungsrechte und Laufzeitbibliotheken des CLI. Das native Linux-Binary von ap51-flash benötigt keinen Pcap-Treiber."
}

pub fn request_stop(child: &mut Child) -> io::Result<()> {
    // SAFETY: The PID belongs to our unreaped child process. SIGTERM allows
    // ap51-flash to run its signal handler and restore interface flags.
    if unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
