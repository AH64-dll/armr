//! Stages an `.apk`, `.xapk` or `.apks` into a game's payload folder.
use crate::profile::contained;
use crate::{check_managed_folder, status, Context, Library, Profile, Result, Status};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek};
use std::path::{Path, PathBuf};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// Only 64-bit ARM code runs on ARMR; the rest is dead weight.
const FOREIGN: [&str; 6] = ["armeabi", "armeabi-v7a", "x86", "x86_64", "mips", "mips64"];

fn foreign_library(name: &str) -> bool {
    name.strip_prefix("lib/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(abi, _)| FOREIGN.contains(&abi))
}
/// What a split APK is for: `config.x86.apk` and `split_config.x86.apk` give
/// `x86`, and a base APK gives nothing.
fn split_of(name: &str) -> Option<&str> {
    let file = name.rsplit('/').next()?.strip_suffix(".apk")?;
    file.strip_prefix("config.")
        .or_else(|| file.split_once("split_config.").map(|(_, config)| config))
}

fn foreign_split(config: &str) -> bool {
    FOREIGN
        .iter()
        .any(|abi| abi.replace('-', "_") == config.replace('-', "_"))
}

fn open<R: Read + Seek>(source: R, name: impl std::fmt::Display) -> Result<ZipArchive<R>> {
    ZipArchive::new(source).context(format!("{name} is not a readable package"))
}
fn open_file(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
    let file = File::open(path).context(path.display())?;
    open(BufReader::new(file), path.display())
}
fn destination(root: &Path, name: &str) -> Result<PathBuf> {
    contained(name)
        .map(|path| root.join(path))
        .ok_or_else(|| format!("Refusing an archive entry outside the game folder: {name}"))
}
fn extract<R: Read + Seek>(archive: &mut ZipArchive<R>, index: usize, to: &Path) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).context(folder.display())?;
    }
    let mut entry = archive.by_index(index).context(to.display())?;
    let mut file = File::create(to).context(to.display())?;
    io::copy(&mut entry, &mut file).context(to.display())?;
    Ok(())
}
fn names<R: Read + Seek>(archive: &ZipArchive<R>) -> Vec<String> {
    // Entries come in archive order, so an index is also a position here.
    (0..archive.len())
        .map(|index| {
            archive
                .name_for_index(index)
                .unwrap_or_default()
                .replace('\\', "/")
        })
        .collect()
}
fn expand_apk<R: Read + Seek>(apk: &mut ZipArchive<R>, payload: &Path) -> Result<usize> {
    let mut count = 0;
    for (index, name) in names(apk).iter().enumerate() {
        if name.ends_with('/') || foreign_library(name) {
            continue;
        }
        extract(apk, index, &destination(payload, name)?)?;
        count += 1;
    }
    Ok(count)
}

/// The value of a top-level string field; enough for an XAPK manifest.
fn json_string<'a>(text: &'a str, field: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("\"{field}\""))?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    rest.strip_prefix('"')?.split('"').next()
}

fn expand(package: &Path, profile: &Profile, payload: &Path) -> Result<usize> {
    let mut outer = open_file(package)?;
    let entries = names(&outer);
    // XAPK and APKS files keep their APKs at the top or, from bundletool,
    // under splits/.
    let mut apks: Vec<usize> = (0..entries.len())
        .filter(|&index| {
            let name = &entries[index];
            let name = name.strip_prefix("splits/").unwrap_or(name);
            name.ends_with(".apk")
                && !name.contains('/')
                && !split_of(name).is_some_and(foreign_split)
        })
        .collect();
    if apks.is_empty() {
        return expand_apk(&mut outer, payload);
    }
    if let (Some(expected), Some(index)) = (
        &profile.package,
        entries.iter().position(|name| name == "manifest.json"),
    ) {
        let mut text = String::new();
        let read = outer
            .by_index(index)
            .context("manifest.json")?
            .read_to_string(&mut text);
        read.context("manifest.json")?;
        if let Some(found) = json_string(&text, "package_name").filter(|f| f != expected) {
            eprintln!("warning: this package is {found}, but the profile expects {expected}");
        }
    }
    // The base APK first, so that splits can only add to it.
    apks.sort_by_key(|&index| split_of(&entries[index]).is_some());
    let mut count = 0;
    let part = payload.join(".armr-split.apk");
    for index in apks {
        println!("  extracting {}", entries[index]);
        extract(&mut outer, index, &part)?;
        count += expand_apk(&mut open_file(&part)?, payload)?;
        fs::remove_file(&part).context(part.display())?;
    }
    for (index, name) in entries.iter().enumerate() {
        if name.starts_with("Android/obb/") && name.ends_with(".obb") {
            println!("  extracting {name}");
            extract(&mut outer, index, &destination(payload, name)?)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Rewrites a zip with every entry stored, for engines that map it.
fn store_uncompressed(path: &Path) -> Result<()> {
    let mut source = open_file(path)?;
    let temporary = path.with_extension("armr-tmp");
    let file = File::create(&temporary).context(temporary.display())?;
    let mut out = ZipWriter::new(BufWriter::new(file));
    for index in 0..source.len() {
        let mut entry = source.by_index(index).context(path.display())?;
        let name = entry.name().to_owned();
        let mut options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(entry.size() >= u64::from(u32::MAX));
        if let Some(time) = entry.last_modified() {
            options = options.last_modified_time(time);
        }
        if entry.is_dir() {
            out.add_directory(name, options).context(path.display())?;
        } else {
            out.start_file(name, options).context(path.display())?;
            io::copy(&mut entry, &mut out).context(path.display())?;
        }
    }
    out.finish()
        .and_then(|mut file| Ok(io::Write::flush(&mut file)?))
        .context(temporary.display())?;
    drop(source);
    fs::rename(&temporary, path).context(path.display())
}

/// An exclusively created directory doubles as the import lock. Never clear
/// a pre-existing directory: after interruption it may hold the only copy of
/// the previous payload or a user's data file.
struct Work {
    path: PathBuf,
    cleanup: bool,
}
impl Work {
    fn create(path: PathBuf) -> Result<Self> {
        fs::create_dir(&path).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists {
            format!("An import is active or interrupted. Inspect {} before retrying; previous files may be there.", path.display())
        } else { format!("{}: {e}", path.display()) })?;
        Ok(Self {
            path,
            cleanup: true,
        })
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        if self.cleanup {
            if let Err(e) = fs::remove_dir_all(&self.path) {
                eprintln!(
                    "Could not clean import workspace {}: {e}",
                    self.path.display()
                );
            }
        }
    }
}

/// Each backup is on the target filesystem. No old file is unlinked on the
/// publication path. Rename the new item aside before restoring its
/// predecessor; if any restore fails, retain both workspaces for recovery.
struct Swap {
    next: PathBuf,
    live: PathBuf,
    old: PathBuf,
    directory: bool,
    backed_up: bool,
    installed: bool,
}
fn vacant(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(format!("Refusing to overwrite {}", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl Swap {
    fn new(next: PathBuf, live: PathBuf, old: PathBuf, directory: bool) -> Self {
        Self {
            next,
            live,
            old,
            directory,
            backed_up: false,
            installed: false,
        }
    }
    fn install(&mut self) -> Result<()> {
        match fs::symlink_metadata(&self.live) {
            Ok(meta)
                if (self.directory && meta.is_dir()) || (!self.directory && meta.is_file()) =>
            {
                vacant(&self.old)?;
                fs::rename(&self.live, &self.old).context(self.live.display())?;
                self.backed_up = true;
            }
            Ok(_) => return Err(format!("Refusing to replace {}", self.live.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(format!("{}: {e}", self.live.display())),
        }
        fs::rename(&self.next, &self.live).context(self.live.display())?;
        self.installed = true;
        Ok(())
    }
    fn rollback(&self) -> Result<()> {
        if self.installed {
            vacant(&self.next)?;
            fs::rename(&self.live, &self.next).context(self.live.display())?;
        }
        if self.backed_up {
            vacant(&self.live)?;
            fs::rename(&self.old, &self.live).context(self.old.display())?;
        }
        Ok(())
    }
}

/// Resolve the nearest existing ancestor before appending new directory
/// names. This lets us reject overlapping data/payload roots before changing
/// the filesystem, including when a profile names an as-yet missing save dir.
fn prospective_dir(path: &Path) -> Result<PathBuf> {
    let mut pending = Vec::new();
    let mut current = path;
    loop {
        match current.canonicalize() {
            Ok(mut result) => {
                for name in pending.into_iter().rev() {
                    result.push(name);
                }
                return Ok(result);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                pending.push(
                    current
                        .file_name()
                        .ok_or("No existing parent for data directory")?,
                );
                current = current.parent().ok_or("No parent for data directory")?;
            }
            Err(e) => return Err(format!("{}: {e}", current.display())),
        }
    }
}

/// Stages `package` as the files of game `id`. The old files stay in place
/// until the new ones are complete; save data is never touched, except for
/// the files that the profile's `import_extract` steps produce.
pub fn import(library: &Library, id: &str, package: &Path, force: bool) -> Result<()> {
    let profile = library.profile(id)?;
    if !package.is_file() {
        return Err(format!("Package not found: {}", package.display()));
    }
    let present = fs::read_dir(&profile.payload).is_ok_and(|mut entries| entries.next().is_some());
    if present && !force {
        return Err(format!(
            "{} is already imported at {}. Add --force to replace it (save data is kept).",
            profile.name,
            profile.payload.display()
        ));
    }
    if let Status::Running(process) = status(library, &profile)? {
        return Err(format!(
            "{} is running (process {process}). Stop it first: armr stop {id}",
            profile.name
        ));
    }
    println!("Importing {} as {}", package.display(), profile.name);
    let parent = profile
        .payload
        .parent()
        .ok_or("A payload directory must have a parent")?;
    let name = profile
        .payload
        .file_name()
        .ok_or("Invalid payload directory")?;
    if profile.payload.exists() {
        check_managed_folder(library, &profile.payload)?;
    }
    fs::create_dir_all(parent).context(parent.display())?;
    let mut lock_name = std::ffi::OsString::from(".");
    lock_name.push(name);
    lock_name.push(".armr-import");
    let mut work = Work::create(parent.join(lock_name))?;
    // Check the payload again after locking: a simultaneous importer may have
    // completed since the original --force check.
    if !force && fs::read_dir(&profile.payload).is_ok_and(|mut e| e.next().is_some()) {
        return Err(format!(
            "{} is already imported. Add --force to replace it.",
            profile.name
        ));
    }
    let data = prospective_dir(&profile.data)?;
    let payload = parent.canonicalize().context(parent.display())?.join(name);
    let work_path = work.path.canonicalize().context(work.path.display())?;
    if data.starts_with(&payload) || payload.starts_with(&data) || data.starts_with(&work_path) {
        return Err("Payload and save directories must be separate".into());
    }
    let next = work.path.join("new-payload");
    fs::create_dir(&next).context(next.display())?;
    let count = stage(&profile, package, &next)?;
    fs::create_dir_all(&data).context(data.display())?;
    let mut derived = if profile.extract.is_empty() {
        None
    } else {
        Some(Work::create(data.join(".armr-data-import"))?)
    };
    let mut swaps = Vec::new();
    if let Some(files) = &derived {
        for (i, step) in profile.extract.iter().enumerate() {
            let live = destination(&data, &step.output)?;
            let relative = live
                .strip_prefix(&data)
                .map_err(|_| "Invalid data output")?;
            if relative.iter().next().is_some_and(|p| {
                p.to_string_lossy()
                    .trim_end_matches([' ', '.'])
                    .eq_ignore_ascii_case(".armr-data-import")
            }) {
                return Err("A derived output names the import workspace".into());
            }
            let folder = live.parent().ok_or("Invalid data output")?;
            // A game's data may already exist. Create only directories below
            // its root; never traverse symlink ancestors for derived files.
            let mut here = data.clone();
            for part in folder
                .strip_prefix(&data)
                .map_err(|_| "Invalid data output")?
            {
                here.push(part);
                match fs::create_dir(&here) {
                    Ok(()) => (),
                    Err(e)
                        if e.kind() == io::ErrorKind::AlreadyExists
                            && fs::symlink_metadata(&here).is_ok_and(|m| m.is_dir()) => {}
                    Err(e) => return Err(format!("{}: {e}", here.display())),
                }
            }
            let mut archive = open_file(&destination(&next, &step.archive)?)?;
            let index = archive
                .index_for_name(&step.entry)
                .ok_or_else(|| format!("{} has no {}", step.archive, step.entry))?;
            let staged = files.path.join(format!("new-{i}"));
            extract(&mut archive, index, &staged)?;
            swaps.push(Swap::new(
                staged,
                live,
                files.path.join(format!("previous-{i}")),
                false,
            ));
        }
    }
    swaps.push(Swap::new(
        next,
        payload,
        work.path.join("previous-payload"),
        true,
    ));
    publish(&mut work, derived.as_mut(), &mut swaps)?;
    println!("Imported {count} files.");
    println!("  game files: {}", profile.payload.display());
    println!("  save data : {}", profile.data.display());
    println!("Start it with: armr run {id}");
    Ok(())
}

fn publish(work: &mut Work, mut derived: Option<&mut Work>, swaps: &mut [Swap]) -> Result<()> {
    // Once an original could have been renamed, Drop must not destroy a
    // backup on a panic or on any incomplete rollback.
    work.cleanup = false;
    if let Some(files) = derived.as_deref_mut() {
        files.cleanup = false;
    }
    let result = swaps.iter_mut().try_for_each(Swap::install);
    if let Err(ref error) = result {
        let failures: Vec<_> = swaps
            .iter()
            .rev()
            .filter_map(|op| op.rollback().err())
            .collect();
        if !failures.is_empty() {
            return Err(format!(
                "{error}; rollback incomplete: {}. Workspaces preserved: {}{}",
                failures.join("; "),
                work.path.display(),
                derived
                    .as_ref()
                    .map(|w| format!(" and {}", w.path.display()))
                    .unwrap_or_default()
            ));
        }
    }
    work.cleanup = true;
    if let Some(files) = derived {
        files.cleanup = true;
    }
    result
}

fn stage(profile: &Profile, package: &Path, payload: &Path) -> Result<usize> {
    let count = expand(package, profile, payload)?;
    if !payload.join(&profile.root_library).is_file() {
        return Err(format!(
            "The package has no {}. ARMR needs the 64-bit ARM (arm64-v8a) build of this game.",
            profile.root_library
        ));
    }
    for name in &profile.repack {
        println!("  storing {name} uncompressed");
        store_uncompressed(&destination(payload, name)?)?;
    }
    Ok(count)
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn failed_restore_never_replaces_or_cleans_the_remaining_original() {
        let dir =
            std::env::temp_dir().join(format!("armr rollback fixture {}", std::process::id()));
        let fixture = Work::create(dir).unwrap();
        let mut work = Work::create(fixture.path.join("stage")).unwrap();
        let staged = work.path.join("new");
        let backup = work.path.join("previous");
        let live = fixture.path.join("live");
        fs::write(&live, b"original").unwrap();
        fs::write(&staged, b"replacement").unwrap();
        let mut op = Swap::new(staged.clone(), live.clone(), backup.clone(), false);
        // The publish protocol disarms cleanup *before* it permits this rename.
        work.cleanup = false;
        op.install().unwrap();
        // A filesystem obstruction during recovery is not ours to replace.
        fs::write(&staged, b"obstruction").unwrap();
        let err = op.rollback().unwrap_err();
        assert!(err.contains("Refusing to overwrite"), "{err}");
        drop(work);
        assert_eq!(fs::read(&backup).unwrap(), b"original");
        assert_eq!(fs::read(&live).unwrap(), b"replacement");
        assert_eq!(fs::read(&staged).unwrap(), b"obstruction");
    }
}
