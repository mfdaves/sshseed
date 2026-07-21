mod cli;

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
            eprintln!(
                "sshseed: setup for {}@{} as '{}' is not implemented yet",
                request.user, request.host, request.alias
            );
            ExitCode::from(1)
        }
        Err(error) => {
            eprintln!("sshseed: {error}\n\nTry 'sshseed --help' for usage.");
            ExitCode::from(2)
        }
    }
}
