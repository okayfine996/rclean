use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Parser;
use xclean::cli::Cli;

fn main() -> ExitCode {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_handler = Arc::clone(&cancel);

    let _ = ctrlc::set_handler(move || {
        cancel_handler.store(true, Ordering::Relaxed);
    });

    let cli = Cli::parse();

    match xclean::run(cli, cancel) {
        Ok(code) => ExitCode::from(code as u8),
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::from(2)
        }
    }
}
