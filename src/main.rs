mod cli;
mod config;
mod openssh;
mod seed;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::parse_env() {
        Ok(cli::Action::Help) => {
            print!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Ok(cli::Action::Version) => {
            println!("sshseed {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(cli::Action::Seed(request)) => {
            if let Err(error) = seed::run(&request) {
                eprintln!("sshseed: {error}");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("sshseed: {error}\n\nTry 'sshseed --help' for usage.");
            ExitCode::from(2)
        }
    }
}
