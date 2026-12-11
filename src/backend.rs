use std::{
    ffi::OsStr,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use eframe::egui;

use crate::{
    adapters::{Adapter, parse_adapters},
    platform, validation,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LOG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub struct OutputLog {
    pub text: String,
    pub truncated: bool,
    revision: u64,
}

impl OutputLog {
    fn append(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.len() > MAX_LOG_BYTES {
            let mut end = self.text.len() - MAX_LOG_BYTES;
            while !self.text.is_char_boundary(end) {
                end += 1;
            }
            self.text.drain(..end);
            self.truncated = true;
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.truncated = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn copy_if_changed(&self, revision: &mut u64, text: &mut String) -> bool {
        if self.revision == *revision {
            return false;
        }
        text.clone_from(&self.text);
        *revision = self.revision;
        true
    }
}

pub struct Discovery {
    pub executable: PathBuf,
    pub version: String,
    pub adapters: Vec<Adapter>,
}

pub struct FlashRequest {
    pub adapter_name: String,
    pub mac: String,
    pub image: PathBuf,
}

enum Request {
    Discover,
    Start(FlashRequest),
    Stop,
    Shutdown,
}

pub enum Event {
    Discovered(Result<Discovery, String>),
    Started,
    StartFailed(String),
    Exited {
        status: ExitStatus,
        stopped: bool,
        output_error: Option<String>,
    },
    Error(String),
}

pub struct Backend {
    requests: mpsc::Sender<Request>,
    pub events: mpsc::Receiver<Event>,
    pub log: Arc<Mutex<OutputLog>>,
    worker: Option<JoinHandle<()>>,
}

impl Backend {
    pub fn new(ctx: egui::Context) -> Self {
        let directory = std::env::current_exe()
            .map_err(|error| error.to_string())
            .and_then(|path| {
                path.parent()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| "GUI-Verzeichnis konnte nicht ermittelt werden.".into())
            });
        Self::with_directory(ctx, directory)
    }

    fn with_directory(ctx: egui::Context, directory: Result<PathBuf, String>) -> Self {
        let (requests, receiver) = mpsc::channel();
        let (sender, events) = mpsc::channel();
        let log = Arc::new(Mutex::new(OutputLog::default()));
        let worker_log = Arc::clone(&log);
        let worker =
            thread::spawn(move || worker_loop(receiver, sender, worker_log, ctx, directory));
        let backend = Self {
            requests,
            events,
            log,
            worker: Some(worker),
        };
        backend.discover();
        backend
    }

    pub fn discover(&self) {
        let _ = self.requests.send(Request::Discover);
    }
    pub fn start(&self, request: FlashRequest) {
        let _ = self.requests.send(Request::Start(request));
    }
    pub fn stop(&self) {
        let _ = self.requests.send(Request::Stop);
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct RunningProcess {
    child: Child,
    readers: Vec<JoinHandle<io::Result<()>>>,
    stop_requested: Option<Instant>,
}

fn worker_loop(
    requests: mpsc::Receiver<Request>,
    events: mpsc::Sender<Event>,
    log: Arc<Mutex<OutputLog>>,
    ctx: egui::Context,
    directory: Result<PathBuf, String>,
) {
    let mut discovery: Option<Discovery> = None;
    let mut running: Option<RunningProcess> = None;
    let mut shutdown = false;
    let emit = |event| {
        let _ = events.send(event);
        ctx.request_repaint();
    };
    loop {
        let request = match requests.recv_timeout(Duration::from_millis(40)) {
            Ok(request) => Some(request),
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Request::Shutdown),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
        };
        match request {
            Some(Request::Discover) if running.is_none() => {
                discovery = None;
                match directory
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|directory| discover_in(directory))
                {
                    Ok(found) => {
                        emit(Event::Discovered(Ok(Discovery {
                            executable: found.executable.clone(),
                            version: found.version.clone(),
                            adapters: found.adapters.clone(),
                        })));
                        discovery = Some(found);
                    }
                    Err(error) => emit(Event::Discovered(Err(error))),
                }
            }
            Some(Request::Start(request)) if running.is_none() => {
                let result = discovery
                    .as_ref()
                    .ok_or_else(|| "Bitte zuerst die Voraussetzungen prüfen.".into())
                    .and_then(|found| start_process(found, request, &log, &ctx));
                match result {
                    Ok(process) => {
                        running = Some(process);
                        emit(Event::Started);
                    }
                    Err(error) => emit(Event::StartFailed(error)),
                }
            }
            Some(Request::Stop | Request::Shutdown) => {
                shutdown |= matches!(request, Some(Request::Shutdown));
                if let Some(process) = &mut running
                    && process.stop_requested.is_none()
                {
                    // It may have exited between the previous poll and this request.
                    if let Err(error) = platform::request_stop(&mut process.child)
                        && !matches!(process.child.try_wait(), Ok(Some(_)))
                    {
                        emit(Event::Error(format!(
                            "Prozess konnte nicht gestoppt werden: {error}"
                        )));
                    }
                    process.stop_requested = Some(Instant::now());
                }
            }
            _ => {}
        }

        if let Some(process) = &mut running {
            if process
                .stop_requested
                .is_some_and(|time| time.elapsed() >= STOP_TIMEOUT)
            {
                if let Err(error) = process.child.kill() {
                    emit(Event::Error(format!(
                        "Prozess konnte nicht beendet werden: {error}"
                    )));
                }
                process.stop_requested = Some(Instant::now());
            }
            match process.child.try_wait() {
                Ok(Some(status)) => {
                    let process = running.take().expect("running child");
                    let output_error = finish_readers(process.readers);
                    emit(Event::Exited {
                        status,
                        stopped: process.stop_requested.is_some(),
                        output_error,
                    });
                }
                Ok(None) => {}
                Err(error) => {
                    emit(Event::Error(format!(
                        "Prozesszustand konnte nicht gelesen werden: {error}"
                    )));
                    // Retain ownership so Stop/Shutdown can still terminate the child.
                }
            }
        }
        if shutdown && running.is_none() {
            break;
        }
    }
}

fn discover_in(directory: &Path) -> Result<Discovery, String> {
    let executable = find_executable(directory)?;
    let version = probe(&executable, "-v")?;
    let help = probe(&executable, "-h")?;
    let adapters = parse_adapters(&help);
    if adapters.is_empty() {
        return Err(format!(
            "Keine verwendbaren Adapter gefunden. Verbinde einen Ethernet-Adapter. {}\n\nCLI-Ausgabe:\n{help}",
            platform::dependency_hint()
        ));
    }
    Ok(Discovery {
        executable,
        version: version.trim().to_owned(),
        adapters,
    })
}

fn find_executable(directory: &Path) -> Result<PathBuf, String> {
    let canonical = directory.join(platform::CLI_NAME);
    if canonical.is_file() {
        return Ok(canonical);
    }
    let candidates: Vec<_> = std::fs::read_dir(directory)
        .map_err(|error| format!("GUI-Verzeichnis nicht lesbar: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let Some(name) = path.file_name().and_then(OsStr::to_str) else {
                return false;
            };
            let matches = name.starts_with("ap51-flash-")
                && if cfg!(windows) {
                    name.ends_with(".exe")
                } else {
                    name.ends_with("-linux")
                };
            matches && path.is_file()
        })
        .collect();
    match candidates.as_slice() {
        [path] => Ok(path.clone()),
        [] => Err(format!(
            "{} fehlt neben der GUI:\n{}\n\nLege das passende ap51-flash-Binary in dieses Verzeichnis. Ein einzelnes versioniertes Upstream-Binary wird ebenfalls erkannt.",
            platform::CLI_NAME,
            directory.display()
        )),
        _ => Err(format!(
            "Mehrere ap51-flash-Binaries gefunden. Benenne das gewünschte Binary in {} um oder entferne die übrigen aus dem GUI-Verzeichnis.",
            platform::CLI_NAME
        )),
    }
}

fn cli_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    platform::configure_command(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn probe(executable: &Path, argument: &str) -> Result<String, String> {
    let mut child = cli_command(executable)
        .arg(argument)
        .spawn()
        .map_err(|error| {
            format!(
                "CLI konnte nicht gestartet werden: {error}\n{}",
                platform::dependency_hint()
            )
        })?;
    let stdout = collect_output(child.stdout.take().expect("piped stdout"));
    let stderr = collect_output(child.stderr.take().expect("piped stderr"));
    let started = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < PROBE_TIMEOUT => {
                thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                break Err("Zeitüberschreitung bei der CLI-Prüfung (5 Sekunden).".to_owned());
            }
            Err(error) => break Err(format!("CLI-Prüfung fehlgeschlagen: {error}")),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let out = stdout
        .join()
        .map_err(|_| "stdout konnte nicht gelesen werden.")?
        .map_err(|error| error.to_string())?;
    let err = stderr
        .join()
        .map_err(|_| "stderr konnte nicht gelesen werden.")?
        .map_err(|error| error.to_string())?;
    let output = format!("{out}{err}");
    match result {
        Ok(status) if status.success() => Ok(output),
        Ok(status) => Err(format!(
            "CLI-Prüfung {argument} fehlgeschlagen ({status}).\n{}\n\n{output}",
            platform::dependency_hint()
        )),
        Err(error) => Err(format!("{error}\n{output}")),
    }
}

fn collect_output(reader: impl Read + Send + 'static) -> JoinHandle<io::Result<String>> {
    thread::spawn(move || {
        let mut output = OutputLog::default();
        stream_output(reader, |text| output.append(text))?;
        Ok(output.text)
    })
}

fn start_process(
    discovery: &Discovery,
    request: FlashRequest,
    log: &Arc<Mutex<OutputLog>>,
    ctx: &egui::Context,
) -> Result<RunningProcess, String> {
    let mac = validation::normalize_mac(&request.mac)?;
    validation::validate_image(&request.image)?;
    // Enumerate again to reject unplugged adapters; use the name/GUID, never
    // a persisted numeric index which may now refer to a different device.
    let current = parse_adapters(&probe(&discovery.executable, "-h")?);
    if !current
        .iter()
        .any(|adapter| adapter.name == request.adapter_name)
    {
        return Err("Der gewählte Adapter ist nicht mehr verfügbar. Bitte aktualisieren.".into());
    }
    let mut child = cli_command(&discovery.executable)
        .arg("-m")
        .arg(mac)
        .arg(&request.adapter_name)
        .arg(&request.image)
        .spawn()
        .map_err(|error| format!("CLI konnte nicht gestartet werden: {error}"))?;
    let mut readers = Vec::new();
    for reader in [
        Box::new(child.stdout.take().expect("piped stdout")) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().expect("piped stderr")),
    ] {
        let log = Arc::clone(log);
        let ctx = ctx.clone();
        readers.push(thread::spawn(move || {
            stream_output(reader, |text| {
                log.lock().expect("output lock").append(text);
                ctx.request_repaint();
            })
        }));
    }
    Ok(RunningProcess {
        child,
        readers,
        stop_requested: None,
    })
}

fn finish_readers(readers: Vec<JoinHandle<io::Result<()>>>) -> Option<String> {
    let errors: Vec<_> = readers
        .into_iter()
        .filter_map(|reader| match reader.join() {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.to_string()),
            Err(_) => Some("Ausgabe-Thread wurde unerwartet beendet.".into()),
        })
        .collect();
    (!errors.is_empty()).then(|| errors.join("\n"))
}

// Decode a byte stream without delaying partial lines or damaging UTF-8
// characters split across pipe reads. This does not interpret CLI messages.
fn stream_output(mut reader: impl Read, mut append: impl FnMut(&str)) -> io::Result<()> {
    let mut buffer = [0; 4096];
    let mut pending = Vec::new();
    loop {
        let count = match reader.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            if !pending.is_empty() {
                append(&String::from_utf8_lossy(&pending));
            }
            return Ok(());
        }
        pending.extend_from_slice(&buffer[..count]);
        loop {
            match std::str::from_utf8(&pending) {
                Ok(text) => {
                    append(text);
                    pending.clear();
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    append(std::str::from_utf8(&pending[..valid]).expect("valid UTF-8 prefix"));
                    match error.error_len() {
                        Some(invalid) => {
                            append("\u{fffd}");
                            pending.drain(..valid + invalid);
                        }
                        None => {
                            pending.drain(..valid);
                            break;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "ap51flash-gui-test-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir(&directory).unwrap();
            let fixture = Self(directory);
            let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ap51-flash.rs");
            let output = Command::new("rustc")
                .arg("--edition=2024")
                .arg(source)
                .arg("-o")
                .arg(fixture.0.join(platform::CLI_NAME))
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            std::fs::write(
                fixture.0.join("firmware ä & spaces.bin"),
                b"not a real image",
            )
            .unwrap();
            fixture
        }

        fn request(&self) -> FlashRequest {
            FlashRequest {
                adapter_name: "mock-ethernet".into(),
                mac: "02:11:22:33:44:55".into(),
                image: self.0.join("firmware ä & spaces.bin"),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            // Only remove the unique directory created by this fixture.
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn next_event(backend: &Backend) -> Event {
        backend
            .events
            .recv_timeout(Duration::from_secs(10))
            .expect("backend event within deadline")
    }

    #[test]
    fn discovers_starts_streams_stops_restarts_and_cleans_up_child() {
        let fixture = Fixture::new();
        let backend = Backend::with_directory(egui::Context::default(), Ok(fixture.0.clone()));
        let Event::Discovered(Ok(found)) = next_event(&backend) else {
            panic!("discovery failed")
        };
        assert_eq!(found.version, "ap51-flash (test fixture)");
        assert_eq!(found.adapters[0].name, "mock-ethernet");

        // A disappeared adapter fails before a flash child is started.
        let mut missing = fixture.request();
        missing.adapter_name = "unplugged".into();
        backend.start(missing);
        assert!(matches!(next_event(&backend), Event::StartFailed(_)));

        backend.start(fixture.request());
        assert!(matches!(next_event(&backend), Event::Started));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let text = backend.log.lock().unwrap().text.clone();
            if text.contains("stdout without newline: Übertragung")
                && text.contains("stderr: raw log")
            {
                break;
            }
            assert!(Instant::now() < deadline, "live output missing: {text}");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            backend
                .events
                .recv_timeout(Duration::from_millis(100))
                .is_err(),
            "CLI must keep running"
        );
        backend.stop();
        assert!(matches!(
            next_event(&backend),
            Event::Exited {
                stopped: true,
                output_error: None,
                ..
            }
        ));

        let exit_image = fixture.0.join("exit.bin");
        std::fs::write(&exit_image, b"fixture").unwrap();
        let mut exit_request = fixture.request();
        exit_request.image = exit_image;
        backend.start(exit_request);
        assert!(matches!(next_event(&backend), Event::Started));
        let Event::Exited {
            status, stopped, ..
        } = next_event(&backend)
        else {
            panic!("expected process exit")
        };
        assert_eq!(status.code(), Some(7));
        assert!(!stopped);

        backend.start(fixture.request());
        assert!(matches!(next_event(&backend), Event::Started));
        let start = Instant::now();
        drop(backend); // Shutdown must reap the still-running child.
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn missing_cli_is_a_discovery_error() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform");
        assert!(find_executable(&directory).is_err());
    }

    #[test]
    fn finds_versioned_binary_and_ignores_signatures_but_rejects_ambiguity() {
        let fixture = Fixture::new();
        let versioned = if cfg!(windows) {
            "ap51-flash-2026.0-i686-npcap.exe"
        } else {
            "ap51-flash-2026.0-x86_64-linux"
        };
        let path = fixture.0.join(versioned);
        std::fs::rename(fixture.0.join(platform::CLI_NAME), &path).unwrap();
        std::fs::write(fixture.0.join(format!("{versioned}.sha256")), b"checksum").unwrap();
        std::fs::write(fixture.0.join(format!("{versioned}.asc")), b"signature").unwrap();
        assert_eq!(find_executable(&fixture.0).unwrap(), path);
        let second = if cfg!(windows) {
            "ap51-flash-other.exe"
        } else {
            "ap51-flash-other-linux"
        };
        std::fs::copy(&path, fixture.0.join(second)).unwrap();
        assert!(find_executable(&fixture.0).is_err());
    }

    #[test]
    fn pipe_output_preserves_split_utf8_and_partial_lines() {
        struct ByteReader<'a>(&'a [u8]);
        impl Read for ByteReader<'_> {
            fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                output[0] = self.0[0];
                self.0 = &self.0[1..];
                Ok(1)
            }
        }
        let mut output = String::new();
        stream_output(
            ByteReader("Übertragung\r50%\nEnde ohne Zeilenumbruch".as_bytes()),
            |text| output.push_str(text),
        )
        .unwrap();
        assert_eq!(output, "Übertragung\r50%\nEnde ohne Zeilenumbruch");
    }

    #[test]
    fn log_limit_does_not_split_unicode() {
        let mut log = OutputLog::default();
        log.append(&"€".repeat(MAX_LOG_BYTES / 3 + 10));
        assert!(log.truncated);
        assert!(log.text.len() <= MAX_LOG_BYTES);
        assert!(log.text.ends_with('€'));
    }
}
