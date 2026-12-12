#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod desktop;
mod error;
mod graphics;
mod log;
mod media;
mod power;
mod tray;

use config::{help_text, parse_args};
use std::process::ExitCode;

fn main() -> ExitCode {
    let opts = match parse_args(std::env::args()) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Error: {e}\n\n{}", help_text());
            return ExitCode::from(2);
        }
    };

    if opts.show_help {
        println!("{}", help_text());
        return ExitCode::SUCCESS;
    }

    log::init(opts.console);
    log_info!("Starting Veil v{}", env!("CARGO_PKG_VERSION"));

    if let Err(e) = app::run(opts) {
        log_error!("Fatal error: {e}");
        eprintln!("Veil fatal error: {e}");
        return ExitCode::FAILURE;
    }

    log_info!("Veil exited cleanly");
    ExitCode::SUCCESS
}
