// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `cargo run -p romevi-api`: write the developer reference into `docs/api`.
//! `cargo run -p romevi-api -- --check`: fail when `docs/api` is not what the code makes, or when
//! an example breaks the brief (each is started as a resource too).
//! `cargo run -p romevi-api -- --examples <file>...`: check only these examples files (paths from
//! the repository's root), start their examples, and list their ids that have no example yet.
//! `cargo run -p romevi-api -- --missing`: list every id that has no example yet, by file.
use std::{collections::BTreeSet, path::PathBuf, process::ExitCode};

const USAGE: &str = "usage: romevi-api [--check | --examples <file>... | --missing]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = romevi_api::root();
    let result = match args.first().map(String::as_str) {
        None => write(&root),
        Some("--check") if args.len() == 1 => check(&root),
        Some("--examples") if args.len() > 1 => files(&root, &args[1..]),
        Some("--missing") if args.len() == 1 => missing(&root),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn write(root: &std::path::Path) -> anyhow::Result<()> {
    let files = romevi_api::generate(root)?;
    romevi_api::write(root, &files)?;
    println!("wrote {} files in {}", files.len(), romevi_api::OUTPUT);
    Ok(())
}

fn check(root: &std::path::Path) -> anyhow::Result<()> {
    romevi_server::log::silence();
    let reference = romevi_api::build::reference(root, None)?;
    let report = romevi_api::examples::check(&reference, true, None)?;
    report.result()?;
    let files = romevi_api::outputs(&reference.api)?;
    let differences = romevi_api::differences(root, &files)?;
    if !differences.is_empty() {
        anyhow::bail!(
            "{}\nrun `cargo run -p romevi-api` and commit docs/api",
            differences.join("\n")
        );
    }
    println!("docs/api is up to date");
    println!("{}", report.summary());
    Ok(())
}

/// `--examples`: these files alone.
fn files(root: &std::path::Path, given: &[String]) -> anyhow::Result<()> {
    romevi_server::log::silence();
    let canonical_root = root.canonicalize()?;
    let mut paths = Vec::new();
    let mut homes = BTreeSet::new();
    for file in given {
        let path = PathBuf::from(file);
        let absolute = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()?.join(&path)
        };
        let absolute = absolute
            .canonicalize()
            .map_err(|error| anyhow::anyhow!("{file}: {error}"))?;
        let relative = absolute
            .strip_prefix(&canonical_root)
            .map_err(|_| anyhow::anyhow!("{file} is not in the repository"))?
            .to_string_lossy()
            .replace('\\', "/");
        homes.insert(relative.clone());
        paths.push(root.join(&relative));
    }
    let reference = romevi_api::build::reference(root, Some(&paths))?;
    let report = romevi_api::examples::check(&reference, true, Some(&homes))?;
    for (file, id) in &report.missing {
        println!("no example yet: {file}: {id}");
    }
    for (file, id) in &report.todo {
        println!("still todo: {file}: {id}");
    }
    if !report.problems.is_empty() {
        anyhow::bail!(
            "{} problems:\n- {}",
            report.problems.len(),
            report.problems.join("\n- ")
        );
    }
    println!(
        "{} examples follow the brief; {} ids of these files have no example and {} are todo",
        report.checked,
        report.missing.len(),
        report.todo.len()
    );
    Ok(())
}

/// `--missing`: every id without an example, and every native's example still todo.
fn missing(root: &std::path::Path) -> anyhow::Result<()> {
    romevi_server::log::silence();
    let reference = romevi_api::build::reference(root, None)?;
    let report = romevi_api::examples::check(&reference, false, None)?;
    for (file, id) in &report.missing {
        println!("{file}\t{id}");
    }
    for (file, id) in &report.todo {
        println!("{file}\t{id}\ttodo");
    }
    eprintln!(
        "{} ids have no example; {} natives' examples are todo",
        report.missing.len(),
        report.todo.len()
    );
    Ok(())
}
