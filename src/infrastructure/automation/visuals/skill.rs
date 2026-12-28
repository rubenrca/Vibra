//! Explicitly opt in to a user-scoped skill. Never modify a project,
//! follow a symlink, or overwrite/delete a different skill with this name.
use super::GUIDE;
use anyhow::{Context, Result, ensure};
use directories::BaseDirs;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn home() -> Result<PathBuf> {
    Ok(BaseDirs::new()
        .context("Home directory unavailable.")?
        .home_dir()
        .canonicalize()?)
}

pub(crate) fn installed() -> bool {
    home().is_ok_and(|root| manage(&root, "status").unwrap_or(false))
}

pub(super) fn run(mode: &str) -> Result<()> {
    let active = manage(&home()?, mode)?;
    println!(
        "Vibra Visualize skill {}",
        if active { "installed" } else { "not installed" }
    );
    Ok(())
}

pub(crate) fn manage_current(install: bool) -> Result<()> {
    manage(&home()?, if install { "setup" } else { "uninstall" })?;
    Ok(())
}

fn manage(home: &Path, mode: &str) -> Result<bool> {
    let mut dir = home.to_owned();
    for name in [".agents", "skills", "vibra-visualize"] {
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Ok(info) => ensure!(
                info.is_dir(),
                "Expected a real directory at {}",
                dir.display()
            ),
            Err(e) if e.kind() == ErrorKind::NotFound && mode == "setup" => {
                fs::DirBuilder::new().mode(0o700).create(&dir)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    let path = dir.join("SKILL.md");
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(&path);
    match file {
        Ok(file) => {
            let meta = file.metadata()?;
            let mut content = Vec::new();
            ensure!(
                meta.is_file()
                    && meta.nlink() == 1
                    && file
                        .take(GUIDE.len() as u64 + 1)
                        .read_to_end(&mut content)
                        .is_ok()
                    && content == GUIDE.as_bytes(),
                "A different or edited skill exists at {}. It was left unchanged.",
                path.display()
            );
            if mode == "uninstall" {
                fs::remove_file(path)?;
                let _ = fs::remove_dir(dir); // only if empty
                return Ok(false);
            }
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound && mode == "setup" => {
            OpenOptions::new()
                .write(true)
                .mode(0o600)
                .create_new(true)
                .custom_flags(libc::O_NOFOLLOW_ANY)
                .open(path)?
                .write_all(GUIDE.as_bytes())?;
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installation_is_optional_and_never_replaces_user_data() {
        let home = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&home).unwrap();
        let file = home.join(".agents/skills/vibra-visualize/SKILL.md");
        assert!(!manage(&home, "status").unwrap());
        assert!(!home.join(".agents").exists());
        for _ in 0..2 {
            assert!(manage(&home, "setup").unwrap());
            assert_eq!(fs::read_to_string(&file).unwrap(), GUIDE);
        }
        assert!(!manage(&home, "uninstall").unwrap());
        assert!(!file.exists());
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, "My own skill").unwrap();
        for mode in ["setup", "uninstall"] {
            assert!(manage(&home, mode).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), "My own skill");
        }
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere"), &file).unwrap();
        assert!(manage(&home, "setup").is_err());
        assert!(!home.join("elsewhere").exists());
        fs::remove_dir_all(home).unwrap();
    }
}
