//! Starting and stopping the game host.
use crate::{session_log, Context, Library, Profile, Result, SessionLine};
use armr_platform::{
    game_lease::GameLease,
    owned_process::{self, Identity},
};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// The host for every game that doesn't name its own.
const HOST: &str = "ArmrCtrEntryProbe";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    NotImported,
    Stopped,
    Running(u32),
    InUse,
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

/// The same double-quote argument grammar serves profile templates and
/// native GUI extra options. The resulting tokens are not shell commands.
pub fn split_arguments(text: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            started = true;
        } else if c.is_ascii_whitespace() && !quoted {
            if std::mem::take(&mut started) {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
            started = true;
        }
    }
    if quoted {
        return Err("unterminated double quote in profile args".into());
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// Tokenize only the input template, never the supplied values.
fn template(
    library: &Library,
    build: &Path,
    profile: &Profile,
    text: &str,
) -> Result<Vec<OsString>> {
    let words = split_arguments(text)?;
    let root_lib = profile.payload.join(&profile.root_library);
    let mut build_prefix = build.as_os_str().to_owned();
    build_prefix.push(std::path::MAIN_SEPARATOR_STR);
    words
        .into_iter()
        .map(|word| {
            let mut arg = OsString::new();
            let mut rest = word.as_str();
            while let Some((left, delimited)) = rest.split_once('{') {
                arg.push(left);
                let Some((key, suffix)) = delimited.split_once('}') else {
                    arg.push("{");
                    arg.push(delimited);
                    rest = "";
                    break;
                };
                match key {
                    "rootlib" => arg.push(&root_lib),
                    "payload" => arg.push(&profile.payload),
                    "data" => arg.push(&profile.data),
                    "id" => arg.push(&profile.id),
                    "name" => arg.push(&profile.name),
                    "build" => arg.push(&build_prefix),
                    "repo" => arg.push(library.root()),
                    "localappdata" => arg.push(
                        armr_package::launch_directory(library.root(), "{localappdata}")
                            .context("profile args")?,
                    ),
                    _ => {
                        arg.push("{");
                        arg.push(key);
                        arg.push("}");
                    }
                }
                rest = suffix;
            }
            arg.push(rest);
            Ok(arg)
        })
        .collect()
}

fn process_file(library: &Library, profile: &Profile) -> PathBuf {
    library
        .runtime_folder()
        .join(format!("game_{}.pid", profile.id))
}

fn control(library: &Library, profile: &Profile) -> Result<GameLease> {
    let path = library
        .runtime_folder()
        .join(format!("game_{}.control.lock", profile.id));
    GameLease::command(&path)
        .context("Another command owns this game's process record or it cannot be reserved")
}
// A foreground waiter may race an explicit stop or the next launch. Leave a
// stale, verifiable record if busy rather than touching a newer session.
fn retire(library: &Library, profile: &Profile, record: &Path, text: &str) {
    if let Ok(_control) = control(library, profile) {
        forget_own(record, text);
    }
}

// Legacy two-line PID files cannot authorize process control: PIDs can be
// reused even by another instance of a host with the same basename.
fn record(pid: u32, id: &Identity) -> Result<String> {
    let image = id
        .image
        .to_str()
        .ok_or("Host image path is not representable in the process record")?;
    Ok(format!("ARMR2\n{pid}\n{}\n{image}", id.start))
}
fn read_record(path: &Path) -> Result<Option<(u32, Identity, String)>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
        Ok(m) if !m.is_file() || m.len() > 512 * 1024 => {
            return Err(format!(
                "Unrecognized process record at {}; leaving it unchanged",
                path.display()
            ))
        }
        Ok(_) => {}
    }

    let text = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut fields = text.splitn(4, '\n');
    let parsed = (|| {
        if fields.next()? != "ARMR2" {
            return None;
        }
        let pid = fields.next()?.parse::<u32>().ok()?;
        let start = fields.next()?.parse::<u64>().ok()?;
        let image = PathBuf::from(fields.next()?);
        (pid > 0 && image.is_absolute()).then_some((pid, Identity { start, image }))
    })();
    let (pid,id) = parsed.ok_or_else(|| format!(
        "Unverified process record at {}. Close the original launcher and inspect it; no process or record was changed.",
        path.display()))?;
    Ok(Some((pid, id, text)))
}
// Publish the entire record at once so a concurrent "list" never sees a
// partially written identity. Only remove a temporary we created ourselves.
fn write_record(path: &Path, data: &str) -> Result<()> {
    let temp = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .context(temp.display())?;
    let result = file
        .write_all(data.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.context(path.display())
}
fn forget_own(path: &Path, text: &str) {
    if fs::read_to_string(path).as_deref().ok() == Some(text) {
        let _ = fs::remove_file(path);
    }
}
fn owner(library: &Library, profile: &Profile) -> Result<Option<(u32, Identity, String)>> {
    let Some((pid, recorded, text)) = read_record(&process_file(library, profile))? else {
        return Ok(None);
    };
    let Some(current) = owned_process::inspect(pid).context("Cannot inspect the recorded host")?
    else {
        return Ok(None);
    };
    // Detached sessions can exit without their record being retired. A
    // different OS birth stamp conclusively means that the recorded child
    // no longer exists, even if its PID and executable name were recycled.
    // Never signal the replacement or delete the record on observation.
    // The normal session lease still protects any independently active game.
    if current.start != recorded.start {
        return Ok(None);
    }
    let build = std::path::absolute(library.build_folder()).context("game host build folder")?;
    let expected = host(&build, profile)?
        .canonicalize()
        .context("Cannot resolve expected game host")?;
    if current != recorded || current.image != expected {
        return Err("Recorded process does not match this game's host and start time; no process or record was changed.".into());
    }
    Ok(Some((pid, recorded, text)))
}
pub fn status(library: &Library, profile: &Profile) -> Result<Status> {
    if let Some((pid, _, _)) = owner(library, profile)? {
        return Ok(Status::Running(pid));
    }
    if GameLease::busy(&profile.payload, &profile.data)
        .context("Cannot verify game file ownership")?
    {
        return Ok(Status::InUse);
    }
    Ok(if profile.imported() {
        Status::Stopped
    } else {
        Status::NotImported
    })
}

/// The read-only launch description shared by CLI and native GUI. Process
/// lifecycle and OS handles remain with the caller.
pub struct LaunchSpec {
    pub executable: PathBuf,
    pub arguments: Vec<OsString>,
}

pub fn prepare_launch(
    library: &Library,
    profile: &Profile,
    timeout: Option<u64>,
    options: &[OsString],
) -> Result<LaunchSpec> {
    if profile.driver == armr_package::GameDriver::ManagedPilot {
        return Err(
            "This managed profile uses the local console: armr run <id> --wait --trusted-owned-apk"
                .into(),
        );
    }
    if profile.driver == armr_package::GameDriver::ManagedMixedPilot {
        return Err(
            "This managed mixed profile requires explicit local APK trust; conventional launch is refused"
                .into(),
        );
    }
    let build = std::path::absolute(library.build_folder()).context("game host build folder")?;
    let executable = host(&build, profile)?;
    let mut arguments = match &profile.arguments {
        Some(text) => template(library, &build, profile, text)?,
        None => {
            let timeout = timeout.unwrap_or(profile.timeout);
            if !armr_package::valid_render_timeout(timeout) {
                return Err("render timeout must be 1..86400 seconds".into());
            }
            vec![
                "--game".into(),
                profile.id.as_str().into(),
                format!("native-render-timeout={timeout}").into(),
            ]
        }
    };
    arguments.extend(options.iter().cloned());
    Ok(LaunchSpec {
        executable,
        arguments,
    })
}

struct OwnedSession {
    child: Child,
    identity: Identity,
    library: Library,
    profile: Profile,
    record: PathBuf,
    text: String,
    host: PathBuf,
    logs: Option<[session_log::SessionLog; 2]>,
    exit: Option<ExitStatus>,
}

impl OwnedSession {
    fn finish(&mut self, exit: ExitStatus) {
        if self.exit.is_none() {
            retire(&self.library, &self.profile, &self.record, &self.text);
            self.exit = Some(exit);
        }
    }
    fn observe(&mut self) -> Result<Option<ExitStatus>> {
        if self.exit.is_none() {
            if let Some(exit) = self.child.try_wait().context(self.host.display())? {
                self.finish(exit);
            }
        }
        Ok(self.exit)
    }
    fn terminate_owned(&mut self) -> Result<()> {
        if self.observe()?.is_none() {
            // A Child handle belongs to the actual spawned process. It never
            // authorizes targeting a replacement process from a stale record.
            if let Err(e) = self.child.kill() {
                if self.observe()?.is_none() {
                    return Err(e.to_string());
                }
            }
        }
        Ok(())
    }
}

enum Started {
    Running(Box<OwnedSession>),
    Exited(ExitStatus, String),
}

// All frontends start and record a child under the exact same short control
// lock and game-file lease preflight. The native host acquires its session
// lease immediately on entry. A GUI session retains the child handle.
fn start(
    library: &Library,
    id: &str,
    timeout: Option<u64>,
    options: &[OsString],
    foreground: bool,
) -> Result<Started> {
    let profile = library.profile(id)?;
    let guard = control(library, &profile)?;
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
        Status::InUse => {
            return Err("Game files are in use by another launcher; close it first.".into())
        }
        Status::Stopped => {}
    }
    profile.validate_native_payload(&profile.payload)?;
    let spec = prepare_launch(library, &profile, timeout, options)?;
    let host = spec.executable;
    let arguments = spec.arguments;
    fs::create_dir_all(&profile.data).context(profile.data.display())?;
    let folder = library.runtime_folder();
    fs::create_dir_all(&folder).context(folder.display())?;

    let mut command = Command::new(&host);
    // Native discovery sees the exact same selected root after chdir. A
    // relative ARMR_HOME inherited as-is would otherwise resolve twice.
    let root = std::path::absolute(library.root()).context("game library root")?;
    command
        .args(&arguments)
        .current_dir(&root)
        .env("ARMR_HOME", &root);
    let logs = if foreground {
        None
    } else {
        let (stdout, out_log) =
            session_log::open(&folder.join(format!("game_{id}_run.log")), false)?;
        let (stderr, err_log) =
            session_log::open(&folder.join(format!("game_{id}_err.log")), true)?;
        command.stdin(Stdio::null()).stdout(stdout).stderr(stderr);
        detach(&mut command);
        Some([out_log, err_log])
    };
    let mut child = command.spawn().context(host.display())?;
    let record = process_file(library, &profile);
    let persisted = (|| {
        let id = owned_process::inspect(child.id())
            .context("Cannot identify the newly started host")?
            .ok_or("Host exited before its process identity could be recorded")?;
        if id.image != host.canonicalize().context(host.display())? {
            return Err("New host has an unexpected executable path".into());
        }
        let text = self::record(child.id(), &id)?;
        write_record(&record, &text)?;
        Ok((text, id))
    })();
    let (text, identity) = match persisted {
        Ok(s) => s,
        Err(error) => {
            // The executable can already be gone while the OS is still
            // publishing its wait status. Give a fast-exit child a bounded
            // chance to report its real code instead of mislabeling it.
            let deadline = Instant::now() + Duration::from_millis(100);
            loop {
                if let Some(exit) = child.try_wait().context(host.display())? {
                    return Ok(Started::Exited(exit, profile.name));
                }
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            // Only our freshly spawned child handle is touched on a failed launch.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    drop(guard);
    Ok(Started::Running(Box::new(OwnedSession {
        child,
        identity,
        library: Library::at(root),
        profile,
        record,
        text,
        host,
        logs,
        exit: None,
    })))
}

/// Starts a game. With wait its output goes to this terminal and the
/// result is its exit code; otherwise logs and the process record stay in .runtime.
pub fn run(library: &Library, id: &str, wait: bool, options: &[String]) -> Result<Option<i32>> {
    let options = options.iter().map(OsString::from).collect::<Vec<_>>();
    let mut session = match start(library, id, None, &options, wait)? {
        Started::Running(game) => game,
        Started::Exited(exit, name) => {
            if wait {
                return Ok(Some(exit.code().unwrap_or(1)));
            }
            return Err(format!("{name} ended at once ({exit})."));
        }
    };
    if wait {
        let result = session.child.wait().context(session.host.display())?;
        session.finish(result);
        return Ok(Some(result.code().unwrap_or(1)));
    }
    std::thread::sleep(Duration::from_millis(300));
    if let Some(result) = session.observe()? {
        return Err(format!(
            "{} ended at once ({result}). See {}",
            session.profile.name,
            library
                .runtime_folder()
                .join(format!("game_{id}_err.log"))
                .display()
        ));
    }
    println!(
        "Started {} (process {})",
        session.profile.name,
        session.child.id()
    );
    println!(
        "  log: {}",
        library
            .runtime_folder()
            .join(format!("game_{id}_run.log"))
            .display()
    );
    // Detached CLI drops only its local handles. The record and host's game
    // lease remain; unlike a GUI, it intentionally leaves the game running.
    Ok(None)
}

pub struct GuiPoll {
    pub running: bool,
    pub exit_code: Option<i32>,
    pub lines: Vec<SessionLine>,
}

/// GUI owns the actual child as well as the same ARMR2 record the CLI uses.
/// No native pipe-draining thread can outlive a GUI session or hang its UI.
pub struct GuiSession {
    session: Box<OwnedSession>,
    stop_requested: Option<Instant>,
    forced: bool,
}
impl GuiSession {
    pub fn start(
        library: &Library,
        id: &str,
        timeout: Option<u64>,
        options: &[OsString],
    ) -> Result<Self> {
        let session = match start(library, id, timeout, options, false)? {
            Started::Running(s) => s,
            Started::Exited(exit, name) => return Err(format!("{name} ended at once ({exit}).")),
        };
        Ok(Self {
            session,
            stop_requested: None,
            forced: false,
        })
    }
    pub fn stop(&mut self) -> Result<()> {
        if self.session.observe()?.is_none() && self.stop_requested.is_none() {
            owned_process::signal(self.session.child.id(), &self.session.identity, false)
                .context("Cannot safely request game stop")?;
            self.stop_requested = Some(Instant::now());
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Result<GuiPoll> {
        let mut exit = self.session.observe()?;
        if exit.is_none()
            && !self.forced
            && self
                .stop_requested
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.session.terminate_owned()?;
            self.forced = true;
            exit = self.session.observe()?;
        }
        let mut lines = Vec::new();
        if let Some(logs) = self.session.logs.as_mut() {
            for log in logs {
                lines.extend(log.poll(exit.is_some())?);
            }
        }
        Ok(GuiPoll {
            running: exit.is_none(),
            exit_code: exit.map(|s| s.code().unwrap_or(1)),
            lines,
        })
    }
}
impl Drop for GuiSession {
    fn drop(&mut self) {
        // Closing the owning UI requests a normal stop and allows a small
        // bounded grace period, then terminates only its retained Child.
        // Never block forever waiting on log readers or an unkillable process.
        if self.session.observe().ok().flatten().is_some() {
            return;
        }
        let _ = self.stop();
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            if self.session.observe().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.session.terminate_owned();
        let until = Instant::now() + Duration::from_millis(1000);
        while Instant::now() < until {
            if self.session.observe().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // If termination failed, retain the record: the CLI can still
        // inspect/stop this host. Observation never deletes another record.
        eprintln!(
            "Owned GUI host did not exit within the close budget; its process record was retained"
        );
    }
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

pub fn stop(library: &Library, id: &str) -> Result<()> {
    let profile = library.profile(id)?;
    let _guard = control(library, &profile)?;
    let Some((pid, owner, text)) = owner(library, &profile)? else {
        if GameLease::busy(&profile.payload, &profile.data)
            .context("Cannot verify game file ownership")?
        {
            return Err("Game files are in use by another launcher; close that launcher. No process was signalled.".into());
        }
        println!("{} is not running.", profile.name);
        return Ok(());
    };
    for (force, seconds) in [(false, 5), (true, 5)] {
        owned_process::signal(pid, &owner, force)
            .context("Cannot safely stop the recorded host")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            if owned_process::inspect(pid)
                .context("Cannot confirm host exit")?
                .as_ref()
                != Some(&owner)
            {
                forget_own(&process_file(library, &profile), &text);
                println!("Stopped {}.", profile.name);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err(format!("{} (process {pid}) did not stop", profile.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_keep_spaces_in_paths() {
        let library = Library::at("/a b");
        let text =
            "payload_dir = p\ndata_dir = d\nroot_lib = l.so\npackage_name=org.armr.fixture\n";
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
                root.join("p").join("l.so").into_os_string(),
                root.join("d").into_os_string(),
                "x=1".into(),
                "host=/a b/c d.dll".into()
            ]
        );
    }
}
