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
use windows::core::{w, HSTRING};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn show_error_dialog(msg: &str) {
    let text = HSTRING::from(msg);
    unsafe {
        let _ = MessageBoxW(None, &text, w!("Veil"), MB_OK | MB_ICONERROR);
    }
}

fn main() -> ExitCode {
    let opts = match parse_args(std::env::args()) {
        Ok(o) => o,
        Err(e) => {
            attach_parent_console();
            eprintln!("Error: {e}\n\n{}", help_text());
            return ExitCode::from(2);
        }
    };

    if opts.show_help {
        attach_parent_console();
        println!("{}", help_text());
        return ExitCode::SUCCESS;
    }

    if opts.console {
        attach_parent_console();
    }

    log::init(opts.console);
    log_info!("Starting Veil v{}", env!("CARGO_PKG_VERSION"));

    if let Err(e) = app::run(opts.clone()) {
        log_error!("Fatal error: {e}");
        if opts.console {
            eprintln!("Veil fatal error: {e}");
        } else {
            show_error_dialog(&format!(
                "Veil failed to start:\n\n{e}\n\nLog: {}",
                log::default_log_path().display()
            ));
        }
        return ExitCode::FAILURE;
    }

    log_info!("Veil exited cleanly");
    ExitCode::SUCCESS
}
