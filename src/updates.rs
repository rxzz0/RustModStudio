use eframe::egui;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;

const STUDIO: &str = "https://github.com/rxzz0/RustModStudio";
const COMPILER: &str = "https://github.com/rxzz0/BinaryAssetBuilder-Red-Alert-3";
const MAKE_BIG: &str = "https://github.com/rxzz0/make-big";
const STUDIO_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Studio, compiler and make-big, in this order.
type Releases = [Result<Option<String>, String>; 3];

#[derive(Default)]
pub struct Check {
    pending: Option<mpsc::Receiver<Releases>>,
    results: Option<Releases>,
    installing: Option<mpsc::Receiver<io::Result<()>>>,
    install_error: Option<String>,
    announce: bool,
    notice: bool,
}

impl Check {
    pub fn installing(&self) -> bool {
        self.installing.is_some()
    }

    pub fn close_when_ready(&mut self) -> bool {
        let Some(result) = self.installing.as_ref().map(mpsc::Receiver::try_recv) else {
            return false;
        };
        match result {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                self.install_error = Some(format!("Update could not start. {error}"));
                self.installing = None;
                false
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.install_error = Some("The update worker stopped.".into());
                self.installing = None;
                false
            }
            Err(mpsc::TryRecvError::Empty) => false,
        }
    }

    /// Checks the latest releases in the background. With `announce`, a newer release opens
    /// the update notice; a failed check stays quiet.
    pub fn start(&mut self, context: &egui::Context, announce: bool) {
        let (send, receive) = mpsc::channel();
        let context = context.clone();
        self.pending = Some(receive);
        self.results = None;
        self.install_error = None;
        self.announce = announce;
        std::thread::spawn(move || {
            let result = [
                status(STUDIO, STUDIO_VERSION),
                compiler_status(),
                make_big_status(),
            ];
            let _ = send.send(result);
            context.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Some(result) = self
            .pending
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            self.pending = None;
            self.results = Some(result);
            self.notice = self.announce && self.updates().is_some();
        }
    }

    /// The newer release tags, when every check succeeded and at least one found an update.
    fn updates(&self) -> Option<[Option<String>; 3]> {
        let releases = self.results.as_ref()?;
        (releases.iter().all(Result::is_ok)
            && releases
                .iter()
                .any(|release| matches!(release, Ok(Some(_)))))
        .then(|| releases.clone().map(Result::unwrap))
    }

    fn install(&mut self, context: &egui::Context, tags: [Option<String>; 3]) {
        let context = context.clone();
        let (send, receive) = mpsc::channel();
        self.installing = Some(receive);
        self.install_error = None;
        std::thread::spawn(move || {
            let _ = send.send(prepare_update(tags));
            context.request_repaint();
        });
    }

    /// Shows the notice the startup check opens while a newer release is available.
    pub fn notice(&mut self, context: &egui::Context, idle: bool) {
        self.poll();
        let Some(tags) = self.updates().filter(|_| self.notice) else {
            return;
        };
        let dialog = egui::Modal::new(egui::Id::new("update notice")).show(context, |ui| {
            ui.set_width(420.0);
            ui.heading("Updates available");
            for (name, tag) in [
                ("Rust Mod Studio", &tags[0]),
                ("Rust Binary Asset Builder", &tags[1]),
                ("make-big", &tags[2]),
            ] {
                if let Some(tag) = tag {
                    ui.label(format!("{name} {tag} is available."));
                }
            }
            if self.installing() {
                ui.label("Preparing updates…");
            } else if !idle {
                ui.label("Update after the build finishes, or later from Settings.");
            }
            if let Some(error) = &self.install_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                let update = ui
                    .add_enabled(idle && !self.installing(), egui::Button::new("Update"))
                    .clicked();
                (update, ui.button("Later").clicked())
            })
            .inner
        });
        let (update, later) = dialog.inner;
        if update {
            self.install(context, tags);
        }
        if later || dialog.should_close() {
            self.notice = false;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, idle: bool) {
        self.poll();
        let version = STUDIO_VERSION.strip_suffix(".0").unwrap_or(STUDIO_VERSION);
        let row_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), row_height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(format!("Version: {version}"));
                if ui
                    .add_enabled(
                        self.pending.is_none() && !self.installing(),
                        egui::Button::new("Check for Updates"),
                    )
                    .clicked()
                {
                    self.start(ui.ctx(), false);
                }
                if let Some(tags) = self.updates()
                    && ui
                        .add_enabled(idle && !self.installing(), egui::Button::new("Update"))
                        .clicked()
                {
                    self.install(ui.ctx(), tags);
                }
            },
        );
        if self.installing() {
            ui.label("Preparing updates…");
        } else if self.pending.is_some() {
            ui.label("Checking for updates…");
        } else if let Some([studio, compiler, make_big]) = &self.results {
            ui.hyperlink_to(
                format!("Rust Binary Asset Builder: {}", status_label(compiler)),
                format!("{COMPILER}/releases"),
            );
            ui.hyperlink_to(
                format!("Rust Mod Studio: {}", status_label(studio)),
                format!("{STUDIO}/releases"),
            );
            ui.hyperlink_to(
                format!("make-big: {}", status_label(make_big)),
                format!("{MAKE_BIG}/releases"),
            );
        }
        if let Some(error) = &self.install_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

fn status(repo: &str, installed: &str) -> Result<Option<String>, String> {
    match latest(repo) {
        Ok(released) if version(&released) > version(installed) => Ok(Some(released)),
        Ok(_) => Ok(None),
        Err(_) => Err("Could not check. Open releases".into()),
    }
}

fn status_label(status: &Result<Option<String>, String>) -> String {
    match status {
        Ok(Some(tag)) => format!("{tag} available"),
        Ok(None) => "Up to date".into(),
        Err(error) => error.clone(),
    }
}

fn compiler_status() -> Result<Option<String>, String> {
    let sdk = crate::paths::sdk_root().map_err(|error| error.to_string())?;
    let compiler = crate::paths::compiler(&sdk);
    tool_status(COMPILER, &compiler, "Rust Binary Asset Builder ", "")
}

fn make_big_status() -> Result<Option<String>, String> {
    let sdk = crate::paths::sdk_root().map_err(|error| error.to_string())?;
    // make-big 1.0.0 predates --version.
    tool_status(
        MAKE_BIG,
        &crate::paths::make_big(&sdk),
        "make-big ",
        "1.0.0",
    )
}

/// The latest release when it is newer than the installed tool. A missing tool is older than
/// any release; one that prints no version counts as `unversioned`.
fn tool_status(
    repo: &str,
    executable: &Path,
    prefix: &str,
    unversioned: &str,
) -> Result<Option<String>, String> {
    let installed = if executable.is_file() {
        let output = hidden_command(executable)
            .arg("--version")
            .output()
            .map_err(|error| error.to_string())?;
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .strip_prefix(prefix)
            .filter(|value| output.status.success() && version(value).is_some())
            .unwrap_or(unversioned)
            .to_owned()
    } else {
        String::new()
    };
    status(repo, &installed)
}

fn hidden_command(executable: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

#[cfg(windows)]
fn prepare_update([studio, compiler, make_big]: [Option<String>; 3]) -> io::Result<()> {
    use std::{fs, io::Write, thread, time};

    let windows =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Missing SystemRoot"))?;
    let studio_exe = std::env::current_exe()?;
    let sdk = crate::paths::sdk_root()?;
    let stamp = time::SystemTime::now()
        .duration_since(time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let staging = sdk.join(format!(".rust-update-{}-{stamp}", std::process::id()));
    fs::create_dir(&staging)?;
    let prepared = (|| {
        let powershell = Path::new(&windows).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let error_log = fs::File::create(staging.join("error.txt"))?;
        let mut updater = hidden_command(&powershell)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
            .env("RMS_UPDATE_STAGING", &staging)
            .env("RMS_UPDATE_STUDIO_EXE", &studio_exe)
            .env("RMS_UPDATE_STUDIO_TAG", studio.unwrap_or_default())
            .env("RMS_UPDATE_COMPILER_TAG", compiler.unwrap_or_default())
            .env("RMS_UPDATE_MAKE_BIG_TAG", make_big.unwrap_or_default())
            .env("RMS_UPDATE_PARENT", std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(error_log)
            .spawn()?;
        let mut script_input = updater
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Could not open the updater input."))?;
        script_input.write_all(include_bytes!("install_update.ps1"))?;
        script_input.write_all(b"\n\n")?;
        drop(script_input);
        loop {
            if staging.join("ready").is_file() {
                return Ok(());
            }
            if updater.try_wait()?.is_some() {
                let error = fs::read_to_string(staging.join("error.txt")).unwrap_or_default();
                return Err(io::Error::other(if error.trim().is_empty() {
                    "Could not prepare the release downloads.".into()
                } else {
                    error.trim().to_owned()
                }));
            }
            thread::sleep(time::Duration::from_millis(100));
        }
    })();
    if prepared.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    prepared
}

#[cfg(not(windows))]
fn prepare_update(_: [Option<String>; 3]) -> io::Result<()> {
    Err(io::Error::other("Updates are available on Windows."))
}

fn latest(repo: &str) -> io::Result<String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let windows =
            std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Missing SystemRoot"))?;
        let mut command = Command::new(std::path::PathBuf::from(windows).join("System32/curl.exe"));
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(not(windows))]
    let mut command = Command::new("curl");
    let output = command
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--location",
            "--max-time",
            "8",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--output",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "--write-out",
            "%{url_effective}",
            &format!("{repo}/releases/latest"),
        ])
        .output()?;
    let url = String::from_utf8_lossy(&output.stdout);
    let release = url.strip_prefix(&format!("{repo}/releases/tag/v"));
    if let Some(release) =
        release.filter(|release| output.status.success() && version(release).is_some())
    {
        Ok(release.into())
    } else {
        Err(io::Error::other("Latest release unavailable"))
    }
}

fn version(text: &str) -> Option<(u32, u32, u32)> {
    let (major, rest) = text.split_once('.')?;
    let (minor, patch) = rest.split_once('.')?;
    Some((
        major.parse().ok()?,
        minor.parse().ok()?,
        patch.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown_text(check: &mut Check) -> Vec<String> {
        let context = egui::Context::default();
        // A new window measures itself in its first frame and paints in the next.
        let _ = context.run(egui::RawInput::default(), |context| {
            check.notice(context, true)
        });
        let output = context.run(egui::RawInput::default(), |context| {
            check.notice(context, true)
        });
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn startup_notice_shows_only_found_updates() {
        let (send, receive) = mpsc::channel();
        let mut check = Check {
            pending: Some(receive),
            announce: true,
            ..Check::default()
        };
        send.send([Ok(Some("9.9.9".into())), Ok(None), Ok(Some("1.0.1".into()))])
            .unwrap();
        let text = shown_text(&mut check);
        assert!(
            text.iter()
                .any(|line| line == "Rust Mod Studio 9.9.9 is available.")
        );
        assert!(
            !text
                .iter()
                .any(|line| line.starts_with("Rust Binary Asset Builder"))
        );

        for releases in [
            [Ok(None), Ok(None), Ok(None)],
            [Ok(None), Ok(None), Err("Could not check.".into())],
        ] {
            let (send, receive) = mpsc::channel();
            let mut check = Check {
                pending: Some(receive),
                announce: true,
                ..Check::default()
            };
            send.send(releases).unwrap();
            assert!(
                !shown_text(&mut check)
                    .iter()
                    .any(|line| line == "Updates available")
            );
        }
    }
}
