//! Standalone fake CLI, compiled by backend tests. Never accesses the network.
use std::{
    io::{self, Write},
    time::Duration,
};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args == ["-v"] {
        println!("ap51-flash (test fixture)");
    } else if args == ["-h"] {
        eprintln!(
            "Usage:\nap51-flash [-m <MAC>] interface image\n\n1: mock-ethernet\n\t(Description: Simulated Ethernet)"
        );
    } else {
        assert_eq!(args.len(), 4, "expected -m MAC interface image");
        assert_eq!(args[0], "-m");
        assert_eq!(args[1], "02:11:22:33:44:55");
        assert_eq!(args[2], "mock-ethernet");
        assert!(std::path::Path::new(&args[3]).is_file());
        if std::path::Path::new(&args[3]).file_stem() == Some(std::ffi::OsStr::new("exit")) {
            // Deliberately misleading text: the wrapper must not interpret it.
            eprintln!("flash complete. Device ready to unplug.");
            std::process::exit(7);
        }
        print!("stdout without newline: Übertragung");
        io::stdout().flush().unwrap();
        eprintln!("stderr: raw log, no status protocol");
        // Keep running just like the real flasher; tests must stop us.
        loop {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
