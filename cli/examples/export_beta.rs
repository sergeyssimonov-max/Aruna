//! Build the standalone TLHdig package.
//!
//! ```text
//! cargo run --locked --release -p aruna --example export_beta -- <archive.zip> [destination]
//! ```
//!
//! The destination is the parent of the edition directory. Pass a fresh
//! directory for trials. Without it, export uses the system downloads folder
//! or the current directory if that folder cannot be determined.
//!
//! [`aruna::export`] builds the package and validates its relative links.
//! Move the entire directory to keep the HTML inventory usable offline.

use aruna::export::{self, PACKAGE};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(zip) = args.next().map(PathBuf::from) else {
        eprintln!("usage: export_beta <archive.zip> [destination]");
        return ExitCode::FAILURE;
    };
    let destination = args
        .next()
        .map(PathBuf::from)
        .or_else(dirs::download_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    // Use the repository fonts so local exports share the same rendering inputs.
    let fonts = match aruna::app::load_fonts(Some(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/fonts"),
    )) {
        Ok(fonts) => fonts,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!("Building {PACKAGE} from {}…", zip.display());
    match export::build_local_with_path(&zip, &destination, &fonts, &aruna::job::Job::unattended())
    {
        Ok((built, root)) => {
            println!();
            println!("package:          {}", root.display());
            println!("CTH groups:       {}", built.groups);
            println!("documents:        {}", built.documents);
            println!("document links:   {}", built.document_links);
            println!("disambiguated:    {}", built.disambiguated);
            println!("stylesheet PIs dropped: {}", built.stylesheet_dropped);
            println!("validation errors: 0");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("\nBUILD FAILED: {err}");
            ExitCode::FAILURE
        }
    }
}
