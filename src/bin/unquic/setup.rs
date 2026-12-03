//! `unquic --setup-systemd`: installs the running binary and its unit on a
//! systemd host. Built only with the `setup-systemd` feature; packages leave
//! it out, since a package manager owns their files.
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
#[cfg(feature = "setup-systemd")]
use std::process::Command;

const BINARY: &str = "/usr/local/sbin/unquic";
// The directory for units the administrator installed: it shadows a package's
// unit in /usr/lib, and a unit in /etc/systemd/system shadows it.
const UNIT: &str = "/usr/local/lib/systemd/system/unquic.service";
const CONFIG: &str = "/etc/unquic/unquic.toml";
const PID_FILE: &str = "/run/unquic.pid";
const FRAGMENTS: &str = "/etc/unquic/unquic.toml.d";
// The files the packages install too. The default configuration is comments
// only: the daemon starts on it, creates no TAP and waits for a reload.
const DEFAULT_CONFIG: &[u8] = include_bytes!("../../../packaging/unquic.toml");
const FRAGMENTS_README: &[u8] = include_bytes!("../../../packaging/fragments-README");

fn under(prefix: &Path, absolute: &str) -> std::path::PathBuf {
    prefix.join(absolute.trim_start_matches('/'))
}

/// Creates missing directories with mode 0755 whatever the caller's umask.
fn directories(path: &Path) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o755).create(path) {
        Ok(()) => fs::set_permissions(path, fs::Permissions::from_mode(0o755)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            directories(path.parent().ok_or(error)?)?;
            directories(path)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

/// Replaces `path` by rename, so a running daemon keeps its old executable.
fn atomic(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent directory"))?;
    directories(parent)?;
    if fs::read(path).ok().as_deref() == Some(bytes) {
        return Ok(());
    }
    let temporary = parent.join(format!(".unquic-setup-{}", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        fs::File::open(parent)?.sync_all()
    })();
    let _ = fs::remove_file(temporary);
    result
}

/// Installs the binary, the unit and the default configuration under
/// `prefix`. Every step is tried; false says one failed.
fn install_files(prefix: &Path, executable: &Path) -> bool {
    let mut success = true;
    let mut step = |name: &str, result: io::Result<&str>| match result {
        Ok(what) => println!("{name}: {what}"),
        Err(error) => {
            eprintln!("unquic: {name}: {error}");
            success = false;
        }
    };
    step(
        "binary",
        fs::read(executable)
            .and_then(|bytes| atomic(&under(prefix, BINARY), &bytes, 0o755))
            .map(|()| BINARY),
    );
    let path = under(prefix, UNIT);
    let unit = super::daemon::unit(Path::new(BINARY), Path::new(CONFIG), Path::new(PID_FILE))
        .and_then(|text| match fs::read(&path) {
            // An edited unit, or another version's, is the operator's to replace.
            Ok(existing) if existing != text.as_bytes() => Ok("kept the unit already there"),
            Ok(_) => Ok(UNIT),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                atomic(&path, text.as_bytes(), 0o644).map(|()| UNIT)
            }
            Err(error) => Err(error),
        });
    step("unit", unit);
    // The fragment directory first: it also creates the configuration's own.
    step(
        "configuration fragments",
        atomic(
            &under(prefix, FRAGMENTS).join("README"),
            FRAGMENTS_README,
            0o644,
        )
        .map(|()| FRAGMENTS),
    );
    // An existing configuration is the operator's, whatever it holds.
    let config = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(under(prefix, CONFIG))
    {
        Ok(mut file) => file
            .set_permissions(fs::Permissions::from_mode(0o644))
            .and_then(|()| file.write_all(DEFAULT_CONFIG))
            .and_then(|()| file.sync_all())
            .map(|()| CONFIG),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Ok("kept the file already there")
        }
        Err(error) => Err(error),
    };
    step("configuration", config);
    success
}

#[cfg(feature = "setup-systemd")]
fn systemctl(arguments: &[&str]) -> bool {
    match Command::new("systemctl")
        .arg("--no-pager")
        .args(arguments)
        .status()
    {
        Ok(status) => status.success(),
        Err(error) => {
            eprintln!("unquic: systemctl {}: {error}", arguments.join(" "));
            false
        }
    }
}

/// Returns the exit status. With a prefix only the files are written there.
#[cfg(feature = "setup-systemd")]
pub fn run(prefix: Option<&Path>, executable: &Path) -> u8 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    if prefix.is_none() && unsafe { libc::geteuid() } != 0 {
        eprintln!("unquic: --setup-systemd needs root (or --prefix DIR to only write the files)");
        return 1;
    }
    let success = install_files(prefix.unwrap_or(Path::new("/")), executable);
    if prefix.is_some() {
        return u8::from(!success);
    }
    let enabled = systemctl(&["--quiet", "is-enabled", "unquic.service"]);
    let reload = systemctl(&["daemon-reload"]);
    let mut start = true;
    if !success || !reload {
        eprintln!("unquic: the service was left as it was");
    } else if enabled {
        // A running daemon is never restarted behind the operator's back.
        println!(
            "service: already enabled; `{BINARY} restart {PID_FILE}` moves a running daemon to this binary"
        );
    } else {
        start = systemctl(&["enable", "--now", "unquic.service"]);
        if start {
            println!("service: enabled and started; edit {CONFIG}, then `systemctl reload unquic`");
        }
    }
    u8::from(!success || !reload || !start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("unquic-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn the_default_configuration_is_a_valid_empty_one() {
        let text = std::str::from_utf8(DEFAULT_CONFIG).unwrap();
        let loaded = crate::config::Loaded::parse(text).unwrap();
        assert!(loaded.config.sessions.is_empty() && loaded.config.endpoints.is_empty());
        // Its commented example is a configuration too, once uncommented.
        let example: String = text
            .lines()
            .filter_map(|line| line.strip_prefix("# "))
            .filter(|line| line.starts_with('[') || line.contains(" = "))
            .map(|line| format!("{line}\n"))
            .collect();
        let loaded = crate::config::Loaded::parse(&example).unwrap();
        assert_eq!(loaded.config.sessions.len(), 1);
        loaded.config.validate().unwrap();
    }

    #[test]
    fn installs_once_replaces_a_changed_binary_and_keeps_what_the_operator_edited() {
        let dir = scratch("install");
        let source = dir.join("source");
        fs::write(&source, "first").unwrap();
        assert!(install_files(&dir, &source));
        let binary = dir.join("usr/local/sbin/unquic");
        let unit = dir.join("usr/local/lib/systemd/system/unquic.service");
        let config = dir.join("etc/unquic/unquic.toml");
        assert_eq!(fs::metadata(&binary).unwrap().mode() & 0o777, 0o755);
        assert_eq!(fs::metadata(&unit).unwrap().mode() & 0o777, 0o644);
        assert_eq!(fs::metadata(&config).unwrap().mode() & 0o777, 0o644);
        assert_eq!(fs::read(&config).unwrap(), DEFAULT_CONFIG);
        let fragments = dir.join("etc/unquic/unquic.toml.d");
        assert_eq!(fs::metadata(&fragments).unwrap().mode() & 0o777, 0o755);
        assert_eq!(
            fs::read(fragments.join("README")).unwrap(),
            FRAGMENTS_README
        );
        let text = fs::read_to_string(&unit).unwrap();
        assert!(text.contains(
            "ExecStart=/usr/local/sbin/unquic start /etc/unquic/unquic.toml /run/unquic.pid\n"
        ));
        // The same binary again leaves the file alone; a new one replaces it by
        // rename, so a process holding the old one keeps it.
        let inode = fs::metadata(&binary).unwrap().ino();
        assert!(install_files(&dir, &source));
        assert_eq!(fs::metadata(&binary).unwrap().ino(), inode);
        let held = fs::File::open(&binary).unwrap();
        fs::write(&source, "second").unwrap();
        assert!(install_files(&dir, &source));
        assert_eq!(fs::read_to_string(&binary).unwrap(), "second");
        assert_ne!(
            fs::metadata(&binary).unwrap().ino(),
            held.metadata().unwrap().ino()
        );
        fs::write(&unit, "operator's unit").unwrap();
        fs::write(&config, "# operator's configuration").unwrap();
        assert!(install_files(&dir, &source));
        assert_eq!(fs::read_to_string(&unit).unwrap(), "operator's unit");
        assert_eq!(
            fs::read_to_string(&config).unwrap(),
            "# operator's configuration"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_step_is_reported_and_the_others_still_run() {
        // No source binary: everything else is still installed.
        let dir = scratch("no-source");
        let source = dir.join("source");
        assert!(!install_files(&dir, &source));
        assert!(
            dir.join("usr/local/lib/systemd/system/unquic.service")
                .is_file()
        );
        assert!(dir.join("etc/unquic/unquic.toml").is_file());
        assert!(!dir.join("usr/local/sbin/unquic").exists());
        fs::remove_dir_all(dir).unwrap();
        // A file where a directory must be fails those steps and keeps the file.
        let dir = scratch("etc-file");
        let source = dir.join("source");
        fs::write(&source, "binary").unwrap();
        fs::write(dir.join("etc"), "keep").unwrap();
        assert!(!install_files(&dir, &source));
        assert_eq!(fs::read_to_string(dir.join("etc")).unwrap(), "keep");
        assert_eq!(
            fs::read_to_string(dir.join("usr/local/sbin/unquic")).unwrap(),
            "binary"
        );
        fs::remove_dir_all(dir).unwrap();
        // A directory where the unit must be is an error, not a kept unit.
        let dir = scratch("unit-directory");
        let source = dir.join("source");
        fs::write(&source, "binary").unwrap();
        fs::create_dir_all(dir.join("usr/local/lib/systemd/system/unquic.service")).unwrap();
        assert!(!install_files(&dir, &source));
        assert!(dir.join("etc/unquic/unquic.toml").is_file());
        fs::remove_dir_all(dir).unwrap();
    }
}
