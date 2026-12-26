//! Stages an `.apk`, `.xapk` or `.apks` into a game's payload folder.
use crate::profile::contained;
use crate::{delete_folder, status, Context, Library, Profile, Result, Status};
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
    let partial = profile.payload.with_extension("armr-partial");
    if partial.exists() {
        delete_folder(library, &partial)?;
    }
    fs::create_dir_all(&partial).context(partial.display())?;
    let staged = stage(&profile, package, &partial).and_then(|count| {
        if profile.payload.exists() {
            delete_folder(library, &profile.payload)?;
        }
        fs::rename(&partial, &profile.payload).context(profile.payload.display())?;
        Ok(count)
    });
    let count = match staged {
        Ok(count) => count,
        Err(error) => {
            let _ = fs::remove_dir_all(&partial);
            return Err(error);
        }
    };
    println!("Imported {count} files.");
    println!("  game files: {}", profile.payload.display());
    println!("  save data : {}", profile.data.display());
    println!("Start it with: armr run {id}");
    Ok(())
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
    fs::create_dir_all(&profile.data).context(profile.data.display())?;
    for step in &profile.extract {
        println!("  extracting {} to the save data", step.entry);
        let mut archive = open_file(&destination(payload, &step.archive)?)?;
        let index = archive
            .index_for_name(&step.entry)
            .ok_or_else(|| format!("{} has no {}", step.archive, step.entry))?;
        extract(
            &mut archive,
            index,
            &destination(&profile.data, &step.output)?,
        )?;
    }
    Ok(count)
}
