use std::{
    io::{self, Write as _},
    path::PathBuf,
    process::Command,
};

use crate::log::PackageName;

fn operation(args: &[&str], stdin: String) -> io::Result<()> {
    let mut pacman = Command::new("sudo")
        .arg("pacman")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .spawn()?;

    pacman.stdin.take().unwrap().write_all(stdin.as_bytes())?;

    let exit = pacman.wait()?;

    if exit.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Other,
            format!("pacman {} failed with exit code {:?}", args.join(" "), exit.code()),
        ))
    }
}

pub fn install_files(files: &[(PackageName, PathBuf)]) -> io::Result<()> {
    if files.is_empty() {
        return Ok(());
    }

    let stdin = files
        .iter()
        .map(|(_, path)| path.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n");

    operation(&["-U", "--noconfirm", "-"], stdin)
}

pub fn remove_packages(names: &[PackageName]) -> io::Result<()> {
    if names.is_empty() {
        return Ok(());
    }

    let stdin = names
        .iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>()
        .join("\n");

    operation(&["-Rdd", "--noconfirm", "-"], stdin)
}
