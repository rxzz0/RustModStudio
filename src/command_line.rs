use crate::{build, build_log::Event, paths};
use std::ffi::OsString;
use std::io;
use std::process::ExitCode;

const USAGE: &str = "+RustModStudio.exe                           Open Rust Mod Studio
RustModStudio.exe --build-mod <name> [options]

  --sdk-root <directory>                    SDK that contains Mods
  --game-data <directory>                   Red Alert 3 Data folder
  --output <directory>                      Parent directory for installed mods
  --version <version>                       Mod version (default 1.00)
  --clear-cache --clear-session --clean     Clear generated SDK build files
  --skip-aptui --skip-global --skip-static
  --skip-big --skip-skudef
  --include-big-files                       Copy archives from Bigs and list them if writing a skudef
  --maps                                    Rebuild map overrides
  --map-version <suffix>                    Optional map suffix such as .12 or _mod
  --detailed

  CLI overrides: --skip-fix --hide-warnings --dxt1-three-color";

pub fn run(args: &[OsString]) -> ExitCode {
    match args {
        [flag] if flag == "--version" || flag == "-V" => {
            println!("Rust Mod Studio {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [help] if help == "--help" || help == "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [command, rest @ ..] if command == "--compiler" => {
            let result = paths::sdk_root()
                .and_then(|sdk| paths::compiler_command(&paths::compiler(&sdk)))
                .and_then(|mut compiler| compiler.args(rest).status());
            match result {
                Ok(status) => ExitCode::from(
                    status
                        .code()
                        .and_then(|code| code.try_into().ok())
                        .unwrap_or(1),
                ),
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        [command, name, options @ ..] if command == "--build-mod" => match request(name, options) {
            Ok(request) => {
                match build::run(request, &build::Cancellation::default(), &mut |event| {
                    if let Event::Line(line) = event {
                        println!("{line}");
                    }
                }) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                }
            }
            Err(error) => {
                eprintln!("{error}\n\n{USAGE}");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn request(name: &OsString, mut args: &[OsString]) -> io::Result<build::Request> {
    let mut request = build::Request {
        sdk: paths::sdk_root()?,
        mod_name: name.to_string_lossy().into_owned(),
        version: "1.00".into(),
        map_version: String::new(),
        game_data: None,
        install: None,
        options: build::Options::default(),
    };
    while let Some((flag, rest)) = args.split_first() {
        args = rest;
        match flag.to_str() {
            Some("--sdk-root" | "--game-data" | "--output" | "--version" | "--map-version") => {
                let (value, rest) = args
                    .split_first()
                    .filter(|(value, _)| flag == "--map-version" || !value.is_empty())
                    .ok_or_else(|| io::Error::other(format!("Missing value for {flag:?}.")))?;
                args = rest;
                match flag.to_str().unwrap() {
                    "--sdk-root" => request.sdk = value.into(),
                    "--game-data" => request.game_data = Some(value.into()),
                    "--output" => request.install = Some(value.into()),
                    "--map-version" => request.map_version = value.to_string_lossy().into_owned(),
                    _ => request.version = value.to_string_lossy().into_owned(),
                }
            }
            Some("--clear-cache") => request.options.clear_cache = true,
            Some("--clear-session") => request.options.clear_session = true,
            Some("--clean") => request.options.clear_mod = true,
            Some("--skip-aptui") => request.options.aptui = false,
            Some("--skip-global") => request.options.global = false,
            Some("--skip-static") => request.options.static_data = false,
            Some("--skip-merge") => request.options.merge_assets = false,
            Some("--skip-fix") => request.options.fix_assets = false,
            Some("--skip-big") => request.options.big = false,
            Some("--skip-skudef") => request.options.skudef = false,
            Some("--include-big-files") => request.options.include_big_files = true,
            Some("--maps" | "--force-maps") => request.options.maps = true,
            Some("--detailed") => request.options.detailed = true,
            Some("--hide-warnings") => request.options.hide_warnings = true,
            Some("--dxt1-three-color") => request.options.dxt1_three_color = true,
            _ => return Err(io::Error::other(format!("Unknown option {flag:?}."))),
        }
    }
    request.options.merge_assets &= request.options.big;
    request.options.fix_assets &= request.options.big && request.options.static_data;
    Ok(request)
}
