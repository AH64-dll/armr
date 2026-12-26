//! `armr list`, `import`, `run`, `stop` and `remove`.
use armr_games::{Library, Result, Status};
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

pub const HELP: &str = "\
ARMR runs Android games on this computer. You need your own copy of a game.

  armr list                             games and their state
  armr import <game> <package> [--force]
                                        stage an .apk, .xapk or .apks file
  armr run <game> [--wait] [options]    start a game; --wait stays attached
  armr stop <game>                      end a running game
  armr remove <game> [--saves]          delete the game files (and saves)";

/// Runs a game command; None when `args` is not one.
pub fn run(args: &[OsString]) -> Option<ExitCode> {
    let command = args.first()?.to_str()?;
    let result = match command {
        "list" => list(&args[1..]),
        "import" => import(&args[1..]),
        "run" => start(&args[1..]),
        "stop" => stop(&args[1..]),
        "remove" => remove(&args[1..]),
        _ => return None,
    };
    Some(result.unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    }))
}

fn usage<T>(text: &str) -> Result<T> {
    Err(format!("Usage: armr {text}"))
}
/// Splits off `flag`; every other argument that starts with `-` is an error.
fn flag<'a>(args: &'a [OsString], name: &str, text: &str) -> Result<(Vec<&'a OsString>, bool)> {
    let (flags, rest): (Vec<_>, Vec<_>) = args
        .iter()
        .partition(|a| a.to_string_lossy().starts_with('-'));
    if flags.iter().any(|f| *f != name) {
        return usage(text);
    }
    Ok((rest, !flags.is_empty()))
}
fn text(argument: &OsString) -> Result<&str> {
    argument
        .to_str()
        .ok_or_else(|| "Game names are plain text".into())
}

fn list(args: &[OsString]) -> Result<ExitCode> {
    if !args.is_empty() {
        return usage("list");
    }
    let library = Library::find()?;
    for id in library.ids()? {
        match library.profile(&id) {
            Ok(profile) => {
                let state = match armr_games::status(&library, &profile)? {
                    Status::NotImported => "not imported".into(),
                    Status::Stopped => "ready".into(),
                    Status::Running(process) => format!("running ({process})"),
                };
                println!(
                    "{id:<14} {state:<16} {} - {}",
                    profile.name, profile.description
                );
            }
            Err(error) => println!("{id:<14} {error}"),
        }
    }
    Ok(ExitCode::SUCCESS)
}
fn import(args: &[OsString]) -> Result<ExitCode> {
    const USAGE: &str = "import <game> <package> [--force]";
    let (rest, force) = flag(args, "--force", USAGE)?;
    let [id, package] = rest[..] else {
        return usage(USAGE);
    };
    armr_games::import(&Library::find()?, text(id)?, Path::new(package), force)?;
    Ok(ExitCode::SUCCESS)
}
fn start(args: &[OsString]) -> Result<ExitCode> {
    let Some((id, options)) = args.split_first() else {
        return usage("run <game> [--wait] [options]");
    };
    let wait = options.iter().any(|option| option == "--wait");
    let options = options
        .iter()
        .filter(|option| *option != "--wait")
        .map(|option| text(option).map(String::from))
        .collect::<Result<Vec<_>>>()?;
    let code = armr_games::run(&Library::find()?, text(id)?, wait, &options)?;
    Ok(match code {
        None | Some(0) => ExitCode::SUCCESS,
        Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1).max(1)),
    })
}
fn stop(args: &[OsString]) -> Result<ExitCode> {
    let [id] = args else {
        return usage("stop <game>");
    };
    armr_games::stop(&Library::find()?, text(id)?)?;
    Ok(ExitCode::SUCCESS)
}
fn remove(args: &[OsString]) -> Result<ExitCode> {
    const USAGE: &str = "remove <game> [--saves]";
    let (rest, saves) = flag(args, "--saves", USAGE)?;
    let [id] = rest[..] else {
        return usage(USAGE);
    };
    armr_games::remove(&Library::find()?, text(id)?, saves)?;
    Ok(ExitCode::SUCCESS)
}
