//! Starting and stopping the game host.
use crate::{profile, Context, Library, Profile, Result};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The host for every game that doesn't name its own.
const HOST: &str = "ArmrCtrEntryProbe";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    NotImported,
    Stopped,
    Running(u32),
}

fn host(build: &Path, profile: &Profile) -> Result<PathBuf> {
    let name = profile.program.as_deref().unwrap_or(HOST);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let path = build.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if path.is_file() {
        return Ok(path);
    }
    if cfg!(not(windows)) && name != HOST {
        return Err(format!(
            "{} uses its own host program, {name}, which is not on Linux yet.",
            profile.name
        ));
    }
    let build = if cfg!(windows) {
        r"windows\Build-ArmrAarch64.ps1"
    } else {
        "xtask/linux_core.sh"
    };
    Err(format!("Not built: {}. Run {build} first.", path.display()))
}

/// Splits an argument template at spaces outside double quotes, then fills
/// in the placeholders, so paths with spaces stay one argument.
fn template(library: &Library, build: &Path, profile: &Profile, text: &str) -> Result<Vec<String>> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for letter in text.chars() {
        match letter {
            '"' => quoted = !quoted,
            ' ' if !quoted => parts.push(String::new()),
            _ => parts.last_mut().expect("never empty").push(letter),
        }
    }
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut build = text(build);
    build.push(std::path::MAIN_SEPARATOR);
    let root_library = text(&profile.payload.join(&profile.root_library));
    parts
        .iter()
        .filter(|part| !part.is_empty())
        .map(|part| {
            let part = part
                .replace("{rootlib}", &root_library)
                .replace("{payload}", &text(&profile.payload))
                .replace("{data}", &text(&profile.data))
                .replace("{id}", &profile.id)
                .replace("{name}", &profile.name)
                .replace("{build}", &build);
            profile::expand(library.root(), &part)
        })
        .collect()
}

fn process_file(library: &Library, profile: &Profile) -> PathBuf {
    library
        .runtime_folder()
        .join(format!("game_{}.pid", profile.id))
}

/// Whether `process` is this game's host and not a later process that got
/// the same number.
fn is_host(process: u32, host: &Path) -> bool {
    let Some(name) = host.file_name() else {
        return false;
    };
    if cfg!(windows) {
        let output = Command::new("tasklist")
            .args(["/FO", "CSV", "/NH", "/FI", &format!("PID eq {process}")])
            .output();
        let wanted = format!("\"{}\"", name.to_string_lossy());
        output.is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim_start()
                .to_lowercase()
                .starts_with(&wanted.to_lowercase())
        })
    } else {
        // A finished process that its parent has not collected has no `exe`.
        fs::read_link(format!("/proc/{process}/exe")).is_ok_and(|program| {
            // After a rebuild the link ends in " (deleted)".
            program
                .file_name()
                .is_some_and(|p| p.to_string_lossy().trim_end_matches(" (deleted)") == name)
        })
    }
}

pub fn status(library: &Library, profile: &Profile) -> Result<Status> {
    let recorded = fs::read_to_string(process_file(library, profile)).ok();
    if let Some((process, program)) = recorded.as_deref().and_then(|text| text.split_once('\n')) {
        if let Ok(process) = process.parse() {
            if is_host(process, Path::new(program)) {
                return Ok(Status::Running(process));
            }
        }
    }
    Ok(if profile.imported() {
        Status::Stopped
    } else {
        Status::NotImported
    })
}

/// Starts a game. With `wait` its output goes to this terminal and the
/// result is its exit code; otherwise it keeps running with its output in
/// `.runtime/`.
pub fn run(library: &Library, id: &str, wait: bool, options: &[String]) -> Result<Option<i32>> {
    let profile = library.profile(id)?;
    match status(library, &profile)? {
        Status::NotImported => {
            return Err(format!(
                "{} is not imported. Run: armr import {id} <your .apk or .xapk>",
                profile.name
            ))
        }
        Status::Running(process) => {
            return Err(format!(
                "{} is already running (process {process})",
                profile.name
            ))
        }
        Status::Stopped => {}
    }
    // Resolve the override in the invoking process, before setting the
    // child's current directory. Use the same absolute build path in the
    // executable lookup, PID record and {build} arguments.
    let build = std::path::absolute(library.build_folder()).context("game host build folder")?;
    let host = host(&build, &profile)?;
    let mut arguments = match &profile.arguments {
        Some(text) => template(library, &build, &profile, text)?,
        None => vec![
            "--game".into(),
            id.into(),
            format!("native-render-timeout={}", profile.timeout),
        ],
    };
    arguments.extend(options.iter().cloned());
    fs::create_dir_all(&profile.data).context(profile.data.display())?;
    let folder = library.runtime_folder();
    fs::create_dir_all(&folder).context(folder.display())?;

    let mut command = Command::new(&host);
    command.args(&arguments).current_dir(library.root());
    let log = folder.join(format!("game_{id}_run.log"));
    if !wait {
        let errors = folder.join(format!("game_{id}_err.log"));
        command
            .stdin(Stdio::null())
            .stdout(File::create(&log).context(log.display())?)
            .stderr(File::create(&errors).context(errors.display())?);
        detach(&mut command);
    }
    let mut child = command.spawn().context(host.display())?;
    let record = process_file(library, &profile);
    fs::write(&record, format!("{}\n{}", child.id(), host.display())).context(record.display())?;
    if wait {
        let result = child.wait().context(host.display())?;
        let _ = fs::remove_file(record);
        return Ok(Some(result.code().unwrap_or(1)));
    }
    // A host that can't start ends at once; say so instead of "started".
    std::thread::sleep(Duration::from_millis(300));
    if let Some(result) = child.try_wait().context(host.display())? {
        let _ = fs::remove_file(record);
        return Err(format!(
            "{} ended at once ({result}). See {}",
            profile.name,
            folder.join(format!("game_{id}_err.log")).display()
        ));
    }
    println!("Started {} (process {})", profile.name, child.id());
    println!("  log: {}", log.display());
    Ok(None)
}

/// Closing the terminal must not end the game.
fn detach(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        // A hidden console of its own.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
}

/// Asks the game's process to end, or makes it.
fn signal(process: u32, force: bool) {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/PID", &process.to_string()]);
        if force {
            command.arg("/F");
        }
        command
    } else {
        let mut command = Command::new("kill");
        command.args([if force { "-KILL" } else { "-TERM" }, &process.to_string()]);
        command
    };
    let _ = command.stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn stop(library: &Library, id: &str) -> Result<()> {
    let profile = library.profile(id)?;
    let running = || match status(library, &profile) {
        Ok(Status::Running(process)) => Some(process),
        _ => None,
    };
    let Some(process) = running() else {
        println!("{} is not running.", profile.name);
        return Ok(());
    };
    for (force, seconds) in [(false, 5), (true, 5)] {
        signal(process, force);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            if running().is_none() {
                let _ = fs::remove_file(process_file(library, &profile));
                println!("Stopped {}.", profile.name);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err(format!("{} (process {process}) did not stop", profile.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_keep_spaces_in_paths() {
        let library = Library::at("/a b");
        let text = "payload_dir = p\ndata_dir = d\nroot_lib = l.so\n";
        let profile = Profile::parse(library.root(), "g", text).unwrap();
        let arguments = template(
            &library,
            &library.build_folder(),
            &profile,
            "{rootlib}  {data} x=1 host=\"{repo}/c d.dll\"",
        );
        let root = Path::new("/a b");
        assert_eq!(
            arguments.unwrap(),
            [
                root.join("p").join("l.so").display().to_string(),
                root.join("d").display().to_string(),
                "x=1".into(),
                "host=/a b/c d.dll".into()
            ]
        );
    }
}
