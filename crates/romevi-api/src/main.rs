//! `cargo run -p romevi-api`: write the developer reference into `docs/api`.
//! `cargo run -p romevi-api -- --check`: fail when `docs/api` is not what the code makes.
fn main() -> std::process::ExitCode {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(_) => {
            eprintln!("usage: romevi-api [--check]");
            return std::process::ExitCode::from(2);
        }
    };
    let root = romevi_api::root();
    let result = romevi_api::generate(&root).and_then(|files| {
        if check {
            let differences = romevi_api::differences(&root, &files)?;
            if !differences.is_empty() {
                anyhow::bail!(
                    "{}\nrun `cargo run -p romevi-api` and commit docs/api",
                    differences.join("\n")
                );
            }
            println!("docs/api is up to date");
        } else {
            romevi_api::write(&root, &files)?;
            println!("wrote {} files in {}", files.len(), romevi_api::OUTPUT);
        }
        Ok(())
    });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
