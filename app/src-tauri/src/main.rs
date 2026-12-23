// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(app_lib::host::FLAG) => app_lib::host::run(args, false),
        Some(app_lib::host::ACP_FLAG) => app_lib::host::run(args, true),
        Some(app_lib::tools::FLAG) => app_lib::tools::run(args),
        _ => app_lib::run(),
    }
}
