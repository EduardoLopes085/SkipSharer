#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(windows)]
mod desktop;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    {
        if desktop::run().is_err() {
            eprintln!("Não foi possível abrir o SkipSharer.");
            return std::process::ExitCode::FAILURE;
        }
        std::process::ExitCode::SUCCESS
    }
    #[cfg(not(windows))]
    {
        eprintln!("O SkipSharer desktop está disponível para Windows.");
        std::process::ExitCode::FAILURE
    }
}
