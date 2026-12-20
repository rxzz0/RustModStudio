use crate::{
    build_log::{self, BuildLog, Event},
    paths,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf, absolute};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub clear_cache: bool,
    pub clear_session: bool,
    pub clear_mod: bool,
    pub aptui: bool,
    pub global: bool,
    pub static_data: bool,
    pub maps: bool,
    pub big: bool,
    pub skudef: bool,
    pub detailed: bool,
    pub launch_after_build: bool,
    pub launch_windowed: bool,
    pub fix_assets: bool,
    pub merge_assets: bool,
    pub include_big_files: bool,
    #[serde(skip)]
    pub hide_warnings: bool,
    #[serde(skip)]
    pub dxt1_three_color: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            clear_cache: false,
            clear_session: false,
            clear_mod: false,
            aptui: true,
            global: true,
            static_data: true,
            maps: false,
            big: true,
            skudef: true,
            detailed: false,
            launch_after_build: false,
            launch_windowed: false,
            fix_assets: true,
            merge_assets: true,
            include_big_files: false,
            hide_warnings: false,
            dxt1_three_color: false,
        }
    }
}

impl Options {
    pub fn all_cache_cleanup_enabled(&self) -> bool {
        self.clear_cache && self.clear_session
    }

    pub fn set_cache_cleanup(&mut self, enabled: bool) {
        self.clear_cache = enabled;
        self.clear_session = enabled;
    }

    fn describe(&self) -> [(&'static str, bool); 12] {
        [
            ("Clear Built Mod", self.clear_mod),
            ("Build AptUI", self.aptui),
            ("Build Global Data", self.global),
            ("Build Static Data", self.static_data),
            ("Merge Assets", self.merge_assets),
            ("Fix Assets", self.fix_assets),
            ("Build Maps", self.maps),
            ("Include BIG Files", self.include_big_files),
            ("Create BIG Files", self.big),
            ("Create Skudef Files", self.skudef),
            ("Show Detailed Buildlog", self.detailed),
            (
                "Launch Game After Build",
                self.skudef && self.launch_after_build,
            ),
        ]
    }
}

pub struct Request {
    pub sdk: PathBuf,
    pub mod_name: String,
    pub version: String,
    pub map_version: String,
    pub game_data: Option<PathBuf>,
    pub install: Option<PathBuf>,
    pub options: Options,
}

#[derive(Default)]
pub struct Cancellation {
    requested: AtomicBool,
    compiler_input: Mutex<Option<ChildStdin>>,
}

impl Cancellation {
    pub fn request(&self) {
        self.requested.store(true, Ordering::Relaxed);
        self.compiler_input.lock().unwrap().take();
    }

    pub fn requested(&self) -> bool {
        self.requested.load(Ordering::Relaxed)
    }

    fn attach(&self, input: ChildStdin) {
        let mut current = self.compiler_input.lock().unwrap();
        if !self.requested() {
            *current = Some(input);
        }
    }
}

pub fn discover_mods(sdk: &Path) -> io::Result<Vec<String>> {
    let mut mods = Vec::new();
    for entry in fs::read_dir(sdk.join("Mods"))? {
        let entry = entry?;
        if is_mod_directory(&entry.path())
            && let Ok(name) = entry.file_name().into_string()
        {
            mods.push(name);
        }
    }
    mods.sort_by_cached_key(|name| name.to_lowercase());
    Ok(mods)
}

fn is_mod_directory(path: &Path) -> bool {
    path.join("Data/Mod.xml").is_file()
        || path.join("mod.babproj").is_file()
        || path.join("mapdir.toml").is_file()
        || path.join("Data/AptUI").is_dir()
        || path.join("Data/AdditionalMaps").is_dir()
        || path.join("Misc/Data/Maps/Official").is_dir()
        || bigs_directory(path).is_ok_and(|directory| directory.is_some())
}

fn bigs_directory(mod_root: &Path) -> io::Result<Option<PathBuf>> {
    let mut directory = None;
    for entry in fs::read_dir(mod_root)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case("Bigs") && entry.path().is_dir() {
            if directory.is_some() {
                return Err(io::Error::other(format!(
                    "Multiple folders named Bigs (ignoring case) in {}.",
                    mod_root.display()
                )));
            }
            directory = Some(entry.path());
        }
    }
    Ok(directory)
}

pub fn is_folder_name(name: &OsStr) -> bool {
    Path::new(name).file_name() == Some(name)
        && name.to_str().is_some_and(|name| {
            !name.ends_with([' ', '.'])
                && !name.contains(['<', '>', ':', '"', '|', '?', '*', '/', '\\'])
                && !name.chars().any(char::is_control)
        })
}

pub fn run(
    request: Request,
    cancel: &Cancellation,
    output: &mut dyn FnMut(Event),
) -> io::Result<()> {
    let runner = Runner::new(request, cancel)?;
    let start = Instant::now();
    let mut log = BuildLog::start(&runner.logs, &runner.mod_name, output)?;
    log.line(format!(
        "Build started (local time): {}",
        build_log::local_timestamp()
    ))?;
    log.line(format!("Mod: {}", runner.mod_name))?;
    log.line("Options:")?;
    let cache_option = match (runner.options.clear_cache, runner.options.clear_session) {
        (true, true) => "On",
        (false, false) => "Off",
        (true, false) => "Build cache only",
        (false, true) => "Session cache only",
    };
    log.line(format!("  Clear Build & Session Caches: {cache_option}"))?;
    for (name, enabled) in runner.options.describe() {
        log.line(format!("  {name}: {}", if enabled { "On" } else { "Off" }))?;
    }
    if runner.options.hide_warnings {
        log.line("  --hide-warnings")?;
    }
    if runner.options.static_data && runner.options.dxt1_three_color {
        log.line("  --dxt1-three-color")?;
    }
    log.line(format!("  Mod Version: {}", runner.version))?;
    log.line(format!("  Map Version: {}", runner.map_version))?;
    log.line("")?;
    log.line("Build log:")?;
    log.line(format!("Building Mod {}", runner.mod_name))?;
    log.flush()?;

    remove_file_if_present(&runner.source_report)?;
    let result = runner.build(&mut log);
    match &result {
        Ok(()) => {
            log.line("Build Completed")?;
            if let Ok(sources) = fs::read_to_string(&runner.source_report) {
                log.line(format!(
                    "Source files compiled: {}",
                    sources.lines().collect::<HashSet<_>>().len()
                ))?;
            }
            if runner.options.skudef && runner.options.launch_after_build && !cancel.requested() {
                match runner.launch_game() {
                    Ok(()) => log.line("Started Red Alert 3 with the built mod.")?,
                    Err(error) => {
                        log.line(format!("Warning: Could not launch Red Alert 3. {error}"))?
                    }
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::Interrupted => log.line("Build cancelled")?,
        Err(error) => log.line(format!("Critical: {error}"))?,
    }
    if let Err(error) = remove_file_if_present(&runner.source_report) {
        log.line(format!(
            "Warning: Could not remove the temporary source report. {error}"
        ))?;
    }
    log.line(format!(
        "Build time taken: {}",
        build_log::format_duration(start.elapsed())
    ))?;
    let saved = log.finish(result.is_ok())?;
    output(Event::Line(format!(
        "Build log saved to {}",
        saved.display()
    )));
    result
}

enum Step {
    ClearCache,
    ClearSession,
    ClearMod,
    AptUi,
    Global,
    Static,
    Merge,
    Fix,
    Maps,
    IncludeBig,
    Big,
    Skudef,
}

impl Step {
    const fn headings(self) -> (u8, &'static str, &'static str) {
        match self {
            Self::ClearCache => (1, "Clearing Build Cache", "Clearing Build Cache"),
            Self::ClearSession => (2, "Clearing Session Cache", "Clearing Session Cache"),
            Self::ClearMod => (3, "Clearing Built Mod", "Clearing Built Mod"),
            Self::AptUi => (4, "Compiling AptUI XML", "Building AptUI"),
            Self::Global => (5, "Compiling Global XML", "Building Global Data"),
            Self::Static => (6, "Compiling Static XML", "Building Static Data"),
            Self::Merge => (7, "Merging Precompiled Assets", "Merging Assets"),
            Self::Fix => (8, "Fixing Linked Assets", "Fixing Assets"),
            Self::Maps => (9, "Compiling Maps", "Building Maps"),
            Self::IncludeBig => (10, "Including BIG Files", "Including BIG Files"),
            Self::Big => (11, "Creating BIG Files", "Creating BIG Files"),
            Self::Skudef => (12, "Creating Skudef File", "Creating Skudef File"),
        }
    }
}

pub const BUILD_STEP_COUNT: u8 = Step::Skudef.headings().0;

struct Runner<'a> {
    sdk: PathBuf,
    mod_name: String,
    version: String,
    map_version: String,
    game_data: Option<PathBuf>,
    build_root: PathBuf,
    mod_root: PathBuf,
    built_mod: PathBuf,
    install: PathBuf,
    logs: PathBuf,
    source_report: PathBuf,
    options: Options,
    compiler: PathBuf,
    make_big: PathBuf,
    cancel: &'a Cancellation,
}

impl<'a> Runner<'a> {
    fn new(request: Request, cancel: &'a Cancellation) -> io::Result<Self> {
        if !is_folder_name(OsStr::new(&request.mod_name)) {
            return Err(io::Error::other("Choose a mod from the SDK Mods folder."));
        }
        if request.version.is_empty()
            || request.version.len() > 64
            || !request
                .version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        {
            return Err(io::Error::other(
                "Enter a version such as 1.00 or 1.00-beta.",
            ));
        }
        let sdk = absolute(&request.sdk)?;
        let mod_root = sdk.join("mods").join(&request.mod_name);
        if !is_mod_directory(&mod_root) {
            return Err(io::Error::other(format!(
                "No mod found at {}.",
                mod_root.display()
            )));
        }
        let input = mod_root.join("data/mod.xml");
        if request.options.static_data && !input.is_file() {
            return Err(io::Error::other(format!("Missing {}", input.display())));
        }
        let build_root = sdk.join("builtmods");
        let built_mod = build_root.join("mods").join(&request.mod_name);
        let logs = sdk.join("buildlogs");
        let game_data = match request.game_data {
            Some(data) if data.is_dir() => Some(absolute(data)?),
            Some(data) => {
                return Err(io::Error::other(format!(
                    "Red Alert 3 Data folder not found at {}",
                    data.display()
                )));
            }
            None => paths::game_data(),
        };
        let install = match request.install {
            Some(install) => absolute(install)?,
            None => paths::mods_install()?,
        }
        .join(&request.mod_name);
        let compiler = paths::compiler(&sdk);
        let make_big = paths::make_big(&sdk);
        if request.options.big && !make_big.is_file() {
            return Err(io::Error::other(format!(
                "make-big.exe missing at {}. Creating BIG files needs it. Install it with Check for Updates in Settings.",
                make_big.display()
            )));
        }
        Ok(Self {
            sdk,
            mod_name: request.mod_name,
            version: request.version,
            map_version: if request.options.maps {
                request.map_version
            } else {
                String::new()
            },
            game_data,
            build_root,
            mod_root,
            built_mod,
            install,
            source_report: logs.join("rust.studio-sources.tmp"),
            logs,
            options: request.options,
            compiler,
            make_big,
            cancel,
        })
    }

    fn build(&self, log: &mut BuildLog<'_>) -> io::Result<()> {
        let options = &self.options;
        if options.clear_cache || options.clear_session || options.clear_mod {
            reject_redirected_output(&self.build_root)?;
        }
        if options.clear_session || options.clear_mod {
            reject_redirected_output(&self.build_root.join("mods"))?;
        }
        if options.clear_cache {
            self.step(Step::ClearCache, log, |_| {
                let cache = self.build_root.join("cache");
                reject_redirected_output(&cache)?;
                remove_directory_if_present(&cache.join("rust-assets"))?;
                remove_directory_if_present(&cache.join("rust-terrain-atlases"))
            })?;
        }
        if options.clear_session {
            self.step(Step::ClearSession, log, |_| self.clear_session())?;
        }
        if options.clear_mod {
            self.step(Step::ClearMod, log, |_| {
                remove_directory_if_present(&self.built_mod)
            })?;
        }

        let data = self.mod_root.join("data");
        let built = self.built_mod.join("data");
        let manifest = built.join("mod.manifest");
        if options.aptui {
            self.step(Step::AptUi, log, |log| {
                let aptui = data.join("aptui");
                if aptui.try_exists()? {
                    self.compiler(
                        log,
                        "compile-aptui",
                        &aptui,
                        &[
                            ("--data-root", &self.sdk),
                            ("--output", &built.join("aptui")),
                        ],
                        &[],
                    )?;
                }
                Ok(())
            })?;
        }
        if options.global {
            self.step(Step::Global, log, |log| {
                let additional = data.join("additionalmaps");
                if additional.try_exists()? {
                    self.compiler(
                        log,
                        "compile-global-sdk",
                        &additional,
                        &[("--sdk-root", &self.sdk), ("--output", &self.build_root)],
                        &[],
                    )?;
                }
                Ok(())
            })?;
        }
        if options.static_data {
            self.step(Step::Static, log, |log| {
                let flags: &[&str] = if options.dxt1_three_color {
                    &["--dxt1-three-color"]
                } else {
                    &[]
                };
                self.compiler(
                    log,
                    "compile-static-sdk",
                    &data.join("mod.xml"),
                    &[("--sdk-root", &self.sdk), ("--output", &self.build_root)],
                    flags,
                )?;
                if !options.merge_assets && !options.fix_assets {
                    self.compiler(log, "finalize-stream", &manifest, &[], &[])?;
                }
                Ok(())
            })?;
        }
        if options.merge_assets {
            self.step(Step::Merge, log, |log| self.merge(log, &built))?;
        }
        if options.fix_assets && manifest.is_file() {
            self.step(Step::Fix, log, |log| {
                self.compiler(
                    log,
                    "fix-assets",
                    &manifest,
                    &[("--references", &self.build_root)],
                    &["--allow-missing-references"],
                )
            })?;
        }
        if options.maps {
            self.step(Step::Maps, log, |log| {
                let maps = self.mod_root.join("Misc/Data/Maps/Official");
                let mut flags = vec!["--map-version", self.map_version.as_str()];
                if options.merge_assets {
                    flags.push("--merge-assets");
                }
                if !options.fix_assets {
                    flags.push("--skip-fix");
                }
                self.compiler(
                    log,
                    "compile-maps-sdk",
                    &maps,
                    &[
                        ("--sdk-root", &self.sdk),
                        ("--references", &self.build_root),
                        ("--output", &maps),
                    ],
                    &flags,
                )
            })?;
        }
        if options.big || options.skudef || options.include_big_files {
            self.package(log)?;
        }
        Ok(())
    }

    fn step(
        &self,
        step: Step,
        log: &mut BuildLog<'_>,
        operation: impl FnOnce(&mut BuildLog<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.check_cancel()?;
        let (number, description, status) = step.headings();
        log.step(number, status);
        log.line(format!("Step {number}: {description}"))?;
        log.flush()?;
        let start = Instant::now();
        let result = operation(log);
        log.line(format!(
            "Step time taken: {}",
            build_log::format_duration(start.elapsed())
        ))?;
        log.flush()?;
        result.map_err(|error| {
            if error.kind() == io::ErrorKind::Interrupted {
                error
            } else {
                io::Error::other(format!("Build failed on step {number}. {error}"))
            }
        })?;
        self.check_cancel()
    }

    fn check_cancel(&self) -> io::Result<()> {
        if self.cancel.requested() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }

    fn clear_session(&self) -> io::Result<()> {
        remove_directory_if_present(&self.build_root.join("session-cache"))
    }

    fn merge(&self, log: &mut BuildLog<'_>, built: &Path) -> io::Result<()> {
        let assets = self.mod_root.join("assets");
        let manifest = built.join("mod.manifest");
        if manifest.is_file() && assets.join("mod").is_dir() {
            self.compiler(
                log,
                "merge-assets",
                &manifest,
                &[("--assets", &assets.join("mod"))],
                &[],
            )?;
        }
        for group in ["additionalmaps", "aptui"] {
            let directory = built.join(group);
            if !directory.try_exists()? {
                continue;
            }
            let mut manifests = fs::read_dir(directory)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()?;
            manifests.sort_unstable();
            for path in manifests {
                if !extension_is(&path, "manifest") {
                    continue;
                }
                let stem = path.file_stem().unwrap();
                if group == "additionalmaps"
                    && !stem
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("mapmetadata_")
                {
                    continue;
                }
                let loose = assets.join(group).join(stem);
                if loose.is_dir() {
                    self.compiler(log, "merge-assets", &path, &[("--assets", &loose)], &[])?;
                    self.compiler(log, "finalize-stream", &path, &[], &["--sort-only"])?;
                }
            }
        }
        if !self.options.fix_assets && manifest.is_file() {
            self.compiler(log, "finalize-stream", &manifest, &[], &["--sort"])?;
        }
        Ok(())
    }

    fn package(&self, log: &mut BuildLog<'_>) -> io::Result<()> {
        let basename = format!("{}_{}", self.mod_name, self.version);
        let streams = format!("{basename}_Streams.big");
        let misc = format!("{basename}_Misc.big");
        let skudef = self.skudef_name();
        fs::create_dir_all(&self.install)?;
        let stage = self.install.join(format!(
            ".build-package-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&stage)?;
        let mut outputs = Vec::new();
        let prepare = (|| {
            if self.options.include_big_files {
                self.step(Step::IncludeBig, log, |log| {
                    let archives = included_big_files(&self.mod_root, [&streams, &misc])?;
                    if archives.is_empty() {
                        log.line("No BIG files found in the mod's Bigs folder.")?;
                    }
                    for (name, source) in archives {
                        self.check_cancel()?;
                        log.line(format!("Including BIG file {name}."))?;
                        fs::copy(&source, stage.join(&name)).map_err(|error| {
                            io::Error::other(format!(
                                "Could not copy {}. {error}",
                                source.display()
                            ))
                        })?;
                        outputs.push(name);
                    }
                    Ok(())
                })?;
            }
            let included_count = outputs.len();
            if self.options.big {
                self.step(Step::Big, log, |log| {
                    let mut packed = |log: &mut BuildLog<'_>, name: &str| {
                        if stage.join(name).is_file() || self.install.join(name).is_file() {
                            if !self.options.detailed {
                                log.line(name)?;
                            }
                            outputs.push(name.to_owned());
                        }
                        Ok::<_, io::Error>(())
                    };
                    if self.built_mod.try_exists()? {
                        let input = [OsStr::new("-x:*.asset"), self.built_mod.as_os_str()];
                        self.make_big(log, &input, &stage.join(&streams))?;
                    }
                    packed(log, &streams)?;
                    if self.lists_misc_big()? {
                        // The compiler picks Misc and map folder files in EA order; make-big packs them.
                        let list = stage.join("misc-files.txt");
                        self.compiler(
                            log,
                            "list-misc-big",
                            &self.mod_root,
                            &[("--output", &list)],
                            &[],
                        )?;
                        if list.is_file() {
                            let mut option = OsString::from("-l:");
                            option.push(&list);
                            self.make_big(log, &[&option], &stage.join(&misc))?;
                        }
                    } else {
                        log.line(
                            "This compiler cannot list Misc.big files for make-big, so it packs Misc.big itself. Use Check for Updates in Settings once a newer compiler is available.",
                        )?;
                        self.compiler(
                            log,
                            "pack-misc-big",
                            &self.mod_root,
                            &[("--output", &stage.join(&misc))],
                            &[],
                        )?;
                    }
                    packed(log, &misc)
                })?;
            }
            if self.options.skudef {
                self.step(Step::Skudef, log, |_| {
                    let mut contents = String::from("mod-game 1.12\r\n");
                    for name in [&streams, &misc] {
                        if stage.join(name).is_file() || self.install.join(name).is_file() {
                            contents.push_str(&format!("add-big {name}\r\n"));
                        }
                    }
                    for name in &outputs[..included_count] {
                        contents.push_str(&format!("add-big {name}\r\n"));
                    }
                    fs::write(stage.join(&skudef), contents)?;
                    outputs.push(skudef);
                    Ok(())
                })?;
            }
            self.check_cancel()
        })();
        if let Err(error) = prepare {
            if let Err(cleanup) = fs::remove_dir_all(&stage) {
                log.line(format!(
                    "Warning: Could not remove {}. {cleanup}",
                    stage.display()
                ))?;
            }
            return Err(error);
        }

        publish(&stage, &self.install, &outputs)?;
        if let Err(error) = fs::remove_dir_all(&stage) {
            log.line(format!(
                "Warning: Could not remove {}. {error}",
                stage.display()
            ))?;
        }
        for name in outputs {
            log.line(format!("Output: {}", self.install.join(name).display()))?;
        }
        Ok(())
    }

    fn skudef_name(&self) -> String {
        format!("{}_{}.skudef", self.mod_name, self.version)
    }

    fn launch_game(&self) -> io::Result<()> {
        let skudef = self.install.join(self.skudef_name());
        if !skudef.is_file() {
            return Err(io::Error::other(format!("Missing {}.", skudef.display())));
        }
        let executable = paths::game_executable(self.game_data.as_deref()).ok_or_else(|| {
            io::Error::other("Could not locate RA3.exe in the installed game folder.")
        })?;
        let mut command = Command::new(&executable);
        if self.options.launch_windowed {
            command.arg("-win");
        }
        command
            .current_dir(
                executable
                    .parent()
                    .expect("RA3.exe is joined to its install directory"),
            )
            .arg("-modConfig")
            .arg(skudef)
            .spawn()?;
        Ok(())
    }

    /// Runs the SDK's make-big.exe. It reads no cancellation input, so a cancel stops it.
    fn make_big(&self, log: &mut BuildLog<'_>, input: &[&OsStr], output: &Path) -> io::Result<()> {
        self.check_cancel()?;
        let mut output_option = OsString::from("-o:");
        output_option.push(output);
        let mut command = paths::compiler_command(&self.make_big)?;
        command
            .arg("-f")
            .args(input)
            .arg(&output_option)
            .current_dir(&self.sdk)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if self.options.detailed {
            let arguments = command
                .get_args()
                .map(OsStr::to_string_lossy)
                .collect::<Vec<_>>()
                .join(" ");
            log.line(format!(
                "Command Line: {} {arguments}",
                self.make_big.display()
            ))?;
        }
        let mut child = command.spawn()?;
        // shortcut: make-big prints a line or two, so its pipes cannot fill before it exits.
        let status = loop {
            if self.cancel.requested() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::Interrupted.into());
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut text = String::new();
        child.stdout.take().unwrap().read_to_string(&mut text)?;
        child.stderr.take().unwrap().read_to_string(&mut text)?;
        let text = text.trim();
        if !status.success() {
            return Err(io::Error::other(format!(
                "make-big exited with {status}. {text}"
            )));
        }
        if self.options.detailed {
            for line in text.lines() {
                log.line(line)?;
            }
        }
        Ok(())
    }

    /// Compilers released before `list-misc-big` (1.0.0 and 1.0.1) still have `pack-misc-big`.
    fn lists_misc_big(&self) -> io::Result<bool> {
        let output = paths::compiler_command(&self.compiler)?
            .arg("--help")
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout).contains("list-misc-big"))
    }

    fn compiler(
        &self,
        log: &mut BuildLog<'_>,
        name: &str,
        input: &Path,
        paths: &[(&str, &Path)],
        flags: &[&str],
    ) -> io::Result<()> {
        self.check_cancel()?;
        let mut command = paths::compiler_command(&self.compiler)?;
        command.arg("--compiler-worker").arg(name).arg(input);
        for (flag, path) in paths {
            command.arg(flag).arg(path);
        }
        if matches!(
            name,
            "compile-global-sdk" | "compile-static-sdk" | "compile-maps-sdk" | "fix-assets"
        ) && let Some(data) = &self.game_data
        {
            command.arg("--game-data").arg(data);
        }
        command.args(flags);
        let show_summaries = matches!(name, "merge-assets" | "fix-assets" | "compile-maps-sdk")
            || (self.options.detailed && matches!(name, "list-misc-big" | "pack-misc-big"));
        command
            .current_dir(&self.sdk)
            .env("BAB_LIVE_BUILDLOG", "1")
            .env(
                "BAB_BUILD_SUMMARIES",
                if show_summaries { "1" } else { "0" },
            )
            .env(
                "BAB_DETAILED_BUILDLOG",
                if self.options.detailed { "1" } else { "0" },
            )
            .env(
                "BAB_XML_BUILDLOG",
                if self.options.detailed { "0" } else { "1" },
            )
            .env("BAB_BUILD_SOURCE_REPORT", &self.source_report)
            .env_remove("BAB_DETAILED_LOG_FILE")
            .env_remove("BAB_BUILD_ARCHIVE_REPORT")
            .stdin(Stdio::piped());
        if self.options.hide_warnings {
            command.env("BAB_NO_WARNINGS", "1");
        }
        if name != "compile-maps-sdk" && std::env::var_os("BAB_ASSET_WORKERS").is_none() {
            command.env("BAB_ASSET_WORKERS", "4");
        }

        let (reader, writer) = io::pipe()?;
        command.stdout(writer.try_clone()?).stderr(writer);
        let mut child = command.spawn()?;
        self.cancel.attach(child.stdin.take().unwrap());
        drop(command);
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        // The compiler prints its fatal diagnostic before it exits. Keep it for the Error Log.
        let mut last_message = Vec::new();
        let drained = (|| {
            while reader.read_until(b'\n', &mut line)? != 0 {
                let text = String::from_utf8_lossy(&line);
                let message = text.trim_end_matches(['\r', '\n']);
                log.line(build_log::worker_timing(message).unwrap_or_else(|| message.to_owned()))?;
                if !text.trim().is_empty() && !text.starts_with("Warning:") {
                    std::mem::swap(&mut last_message, &mut line);
                }
                line.clear();
            }
            Ok::<_, io::Error>(())
        })();
        drop(reader);
        let status = child.wait();
        self.cancel.compiler_input.lock().unwrap().take();
        self.check_cancel()?;
        let status = status?;
        drained?;
        if status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&last_message);
            let detail = detail.trim();
            let failure = if detail.is_empty()
                || detail.starts_with("Error:")
                || detail.starts_with("Critical:")
            {
                format!("{name} exited with {status}.")
            } else {
                format!("{name} exited with {status}. {detail}")
            };
            Err(io::Error::other(failure))
        }
    }
}

fn included_big_files(
    mod_root: &Path,
    generated_names: [&str; 2],
) -> io::Result<Vec<(String, PathBuf)>> {
    let Some(directory) = bigs_directory(mod_root)? else {
        return Ok(Vec::new());
    };
    let mut archives = Vec::new();
    let mut filenames: HashSet<_> = generated_names
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if !extension_is(&path, "big") || !path.metadata()?.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .filter(|name| is_folder_name(name))
            .and_then(OsStr::to_str)
            .ok_or_else(|| {
                io::Error::other(format!("Invalid BIG filename at {}.", path.display()))
            })?;
        if !filenames.insert(name.to_lowercase()) {
            return Err(io::Error::other(format!(
                "BIG filename {name} conflicts with another included or generated archive."
            )));
        }
        archives.push((name.to_owned(), path));
    }
    archives.sort_by_cached_key(|(name, _)| name.to_lowercase());
    Ok(archives)
}

fn publish(stage: &Path, install: &Path, names: &[String]) -> io::Result<()> {
    let mut moved = Vec::new();
    let result = (|| {
        for name in names {
            let source = stage.join(name);
            if !source.is_file() {
                continue;
            }
            let destination = install.join(name);
            let backup = stage.join(format!("{name}.previous"));
            let previous = destination.try_exists()?;
            if previous {
                if !destination.is_file() {
                    return Err(io::Error::other(format!(
                        "Could not replace the file at {}.",
                        destination.display()
                    )));
                }
                fs::rename(&destination, &backup)?;
            }
            moved.push((destination.clone(), previous.then_some(backup)));
            fs::rename(source, destination)?;
        }
        Ok::<_, io::Error>(())
    })();
    if let Err(error) = result {
        let mut recovery = None;
        for (destination, backup) in moved.into_iter().rev() {
            let restore = match backup {
                Some(backup) => fs::rename(backup, &destination),
                None => remove_file_if_present(&destination),
            };
            if let Err(restore) = restore {
                recovery = Some(restore);
            }
        }
        return Err(io::Error::other(match recovery {
            Some(restore) => format!(
                "Could not publish the build. {error} Rollback error: {restore} Recovery files: {}",
                stage.display()
            ),
            None => format!(
                "Could not publish the build. {error} Staged files: {}",
                stage.display()
            ),
        }));
    }
    Ok(())
}

fn extension_is(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

fn reject_redirected_output(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if is_redirect(&metadata) => Err(io::Error::other(format!(
            "Build output directory is redirected at {}.",
            path.display()
        ))),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn is_redirect(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

fn remove_directory_if_present(path: &Path) -> io::Result<()> {
    reject_redirected_output(path)?;
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn remove_file_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
