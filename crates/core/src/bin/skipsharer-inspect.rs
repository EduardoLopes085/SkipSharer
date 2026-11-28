#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use skipsharer_core::paths::inspect_windows_file;
    use std::env;

    const USAGE: &str = "Uso\n  skipsharer-inspect <caminho absoluto do arquivo>";
    let mut args = env::args_os().skip(1);
    let path = args.next();
    if args.next().is_some() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    match path.as_deref().and_then(|value| value.to_str()) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(path) => match inspect_windows_file(path) {
            Ok(size) => {
                println!("Arquivo aceito para inspeção. Tamanho de {size} bytes.");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("Arquivo recusado. {error}.");
                ExitCode::FAILURE
            }
        },
        None => {
            eprintln!("Informe um caminho válido.\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("A inspeção de arquivos está disponível no Windows.");
    ExitCode::FAILURE
}
