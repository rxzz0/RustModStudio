use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const OUTCOMES: [&str; 2] = ["success", "failed"];

pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{:02}:{:02}:{:02}.{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        duration.subsec_millis() / 10
    )
}

#[cfg(test)]
#[test]
fn formats_build_durations_with_hours_and_hundredths() {
    assert_eq!(format_duration(Duration::from_secs(3600)), "01:00:00.00");
    assert_eq!(
        format_duration(Duration::from_millis(61_239)),
        "00:01:01.23"
    );
}

pub fn worker_timing(line: &str) -> Option<String> {
    // The standalone compiler keeps its own diagnostic precision. Studio writes
    // hundredths of a second to both its live and saved logs.
    let (prefix, message) = if let Some((clock, message)) = line
        .strip_prefix('[')
        .and_then(|line| line.split_once("] "))
        && let Some(short) = hundredth_clock(clock)
    {
        (format!("[{short}] "), message)
    } else {
        (String::new(), line)
    };
    if let Some((label, value)) = message.split_once(": ") {
        match label.trim_start() {
            "Total Processing Time"
            | "Longest Processing Time"
            | "Total Processing Time for All Types" => {
                let (clock, suffix) = value.split_at(value.find(' ').unwrap_or(value.len()));
                if let Some(short) = hundredth_clock(clock) {
                    return Some(format!("{prefix}{label}: {short}{suffix}"));
                }
            }
            "Average Processing Time" => {
                if let Some(seconds) = value
                    .strip_suffix(" seconds")
                    .and_then(|value| value.parse::<f64>().ok())
                    .and_then(|value| Duration::try_from_secs_f64(value).ok())
                {
                    return Some(format!("{prefix}{label}: {}", format_duration(seconds)));
                }
            }
            _ => {}
        }
    }
    if (message.starts_with("Packed ") || message.starts_with("Verified existing BIG with "))
        && let Some((description, elapsed)) = message.rsplit_once(" in ")
        && let Some(elapsed) = elapsed
            .strip_suffix('s')
            .and_then(|value| value.parse::<f64>().ok())
            .and_then(|value| Duration::try_from_secs_f64(value).ok())
    {
        return Some(format!(
            "{prefix}{description} in {}",
            format_duration(elapsed)
        ));
    }
    (!prefix.is_empty()).then(|| format!("{prefix}{message}"))
}

fn hundredth_clock(clock: &str) -> Option<&str> {
    let (whole, fraction) = clock.split_once('.')?;
    let mut fields = whole.split(':');
    let hours = fields.next()?;
    let minutes = fields.next()?;
    let seconds = fields.next()?;
    if hours.len() >= 2
        && minutes.len() == 2
        && seconds.len() == 2
        && fields.next().is_none()
        && fraction.len() == 7
        && [hours, minutes, seconds, fraction]
            .iter()
            .all(|field| field.bytes().all(|byte| byte.is_ascii_digit()))
    {
        Some(&clock[..whole.len() + 3])
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn formats_worker_timings_without_changing_asset_names() {
    assert_eq!(
        worker_timing("[00:00:05.1129423]       Longest Processing Time: 00:00:01.0723456 (Track)")
            .as_deref(),
        Some("[00:00:05.11]       Longest Processing Time: 00:00:01.07 (Track)")
    );
    assert_eq!(
        worker_timing("[00:00:05.1129423]       Average Processing Time: 0.0123456 seconds")
            .as_deref(),
        Some("[00:00:05.11]       Average Processing Time: 00:00:00.01")
    );
    assert!(worker_timing("Art/Effects/Clock.0123456.xml").is_none());
}

#[cfg(windows)]
pub fn local_timestamp() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    let mut time = SYSTEMTIME::default();
    // GetLocalTime fills the caller's SYSTEMTIME with local calendar fields.
    unsafe { GetLocalTime(&mut time) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:02}",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds / 10
    )
}

#[cfg(not(windows))]
pub fn local_timestamp() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d %H:%M:%S.00")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map_or_else(
            || "Unavailable".into(),
            |output| String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )
}

pub enum Event {
    Line(String),
    Step(u8, &'static str),
}

pub struct BuildLog<'a> {
    directory: PathBuf,
    prefix: String,
    writer: BufWriter<File>,
    last_flush: Instant,
    output: &'a mut dyn FnMut(Event),
    _lock: File,
}

impl<'a> BuildLog<'a> {
    pub fn start(
        directory: &Path,
        mod_name: &str,
        output: &'a mut dyn FnMut(Event),
    ) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let lock = lock_logs(directory)?;
        let running = directory.join("rust-1-running.log");
        if running.try_exists()? {
            let prefix = interrupted_log_prefix(&running);
            fs::rename(&running, log_path(directory, &prefix, 1, "failed"))?;
        }
        rotate(directory)?;
        let file = File::create_new(running)?;
        Ok(Self {
            directory: directory.to_owned(),
            prefix: format!("{mod_name}-build"),
            writer: BufWriter::with_capacity(64 * 1024, file),
            last_flush: Instant::now(),
            output,
            _lock: lock,
        })
    }

    pub fn line(&mut self, line: impl Into<String>) -> io::Result<()> {
        let line = line.into();
        let line = if line.contains(r"\?\") {
            line.replace(r"\\\\?\\UNC\\", r"\\\\")
                .replace(r"\\\\?\\", "")
                .replace(r"\\?\UNC\", r"\\")
                .replace(r"\\?\", "")
        } else {
            line
        };
        writeln!(self.writer, "{line}")?;
        (self.output)(Event::Line(line));
        if self.last_flush.elapsed() >= Duration::from_millis(200) {
            self.flush()?;
        }
        Ok(())
    }

    pub fn step(&mut self, number: u8, status: &'static str) {
        (self.output)(Event::Step(number, status));
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()?;
        self.last_flush = Instant::now();
        Ok(())
    }

    pub fn finish(mut self, succeeded: bool) -> io::Result<PathBuf> {
        self.flush()?;
        drop(self.writer);
        let path = log_path(
            &self.directory,
            &self.prefix,
            1,
            if succeeded { "success" } else { "failed" },
        );
        fs::rename(self.directory.join("rust-1-running.log"), &path)?;
        Ok(path)
    }
}

pub fn saved_logs(directory: &Path) -> Vec<PathBuf> {
    let mut paths = saved_log_paths(directory).unwrap_or_default();
    paths.sort_unstable();
    paths.into_iter().map(|(_, path)| path).collect()
}

pub fn delete_saved_log(directory: &Path, path: &Path) -> io::Result<()> {
    let _lock = lock_logs(directory)?;
    if !saved_logs(directory).iter().any(|saved| saved == path) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Saved log is unavailable",
        ));
    }
    fs::remove_file(path)
}

fn lock_logs(directory: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share the lock with Rust builds run from the old SDK script.
        options.share_mode(0);
    }
    let lock = options.open(directory.join("rust.lock")).map_err(|error| {
        io::Error::other(format!(
            "Could not lock buildlogs in {}. Check for another build in this SDK. {error}",
            directory.display()
        ))
    })?;
    #[cfg(not(windows))]
    lock.try_lock().map_err(io::Error::other)?;
    Ok(lock)
}

fn rotate(directory: &Path) -> io::Result<()> {
    let mut paths = saved_log_paths(directory)?;
    paths.sort_unstable_by_key(|(slot, _)| std::cmp::Reverse(*slot));
    for (slot, path) in paths {
        if slot == 3 {
            fs::remove_file(path)?;
        } else if let Some((prefix, _, outcome)) = log_parts(&path) {
            fs::rename(&path, log_path(directory, prefix, slot + 1, outcome))?;
        }
    }
    Ok(())
}

fn saved_log_paths(directory: &Path) -> io::Result<Vec<(u8, PathBuf)>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if let Some((_, slot, _)) = log_parts(&path)
            && entry.file_type()?.is_file()
        {
            paths.push((slot, path));
        }
    }
    Ok(paths)
}

fn log_parts(path: &Path) -> Option<(&str, u8, &str)> {
    let (base, outcome) = path
        .file_name()?
        .to_str()?
        .strip_suffix(".log")?
        .rsplit_once('-')?;
    let (prefix, slot) = base.rsplit_once('-')?;
    let slot = match slot {
        "1" => 1,
        "2" => 2,
        "3" => 3,
        _ => return None,
    };
    (OUTCOMES.contains(&outcome) && (prefix == "rust" || prefix.ends_with("-build")))
        .then_some((prefix, slot, outcome))
}

fn interrupted_log_prefix(path: &Path) -> String {
    use std::io::{BufRead, BufReader};
    let name = File::open(path).ok().and_then(|file| {
        BufReader::new(file)
            .lines()
            .take(2)
            .map_while(Result::ok)
            .find_map(|line| line.strip_prefix("Mod: ").map(str::to_owned))
    });
    match name {
        Some(name) if crate::build::is_folder_name(name.as_ref()) => format!("{name}-build"),
        _ => "rust".into(),
    }
}

fn log_path(directory: &Path, prefix: &str, slot: u8, outcome: &str) -> PathBuf {
    directory.join(format!("{prefix}-{slot}-{outcome}.log"))
}

#[test]
fn named_logs_rotate_with_legacy_logs_and_keep_interrupted_mod_name() -> io::Result<()> {
    let directory = std::env::temp_dir().join(format!("studio-log-names-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let result = (|| {
        fs::write(directory.join("rust-1-success.log"), "legacy")?;
        fs::write(directory.join("ea-1-success.log"), "EA")?;
        let mut output = |_| {};
        {
            let mut first = BuildLog::start(&directory, "Mod-2", &mut output)?;
            first.line("Build started")?;
            first.line("Mod: Mod-2")?;
            first.flush()?;
        }
        let next = BuildLog::start(&directory, "Surge Test", &mut output)?.finish(true)?;
        assert_eq!(next, directory.join("Surge Test-build-1-success.log"));
        assert_eq!(
            saved_logs(&directory),
            [
                next,
                directory.join("Mod-2-build-2-failed.log"),
                directory.join("rust-3-success.log"),
            ],
        );
        BuildLog::start(&directory, "Surge Test", &mut output)?.finish(false)?;
        assert!(!directory.join("rust-3-success.log").exists());
        assert!(directory.join("ea-1-success.log").is_file());
        Ok(())
    })();
    fs::remove_dir_all(directory)?;
    result
}
