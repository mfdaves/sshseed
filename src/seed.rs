use crate::cli::SeedRequest;
use crate::config::{self, ConfigState, Paths};
use crate::openssh::{self, KeyState};

pub fn run(request: &SeedRequest) -> Result<(), String> {
    let paths = Paths::discover(&request.alias)?;
    config::ensure_layout(&paths)?;
    let key_state = openssh::ensure_key(&paths, &request.alias)?;
    let config_state = config::install(request, &paths)?;

    match key_state {
        KeyState::Created => println!("Created {}", paths.private_key.display()),
        KeyState::Existing => println!("Using existing key {}", paths.private_key.display()),
    }
    match config_state {
        ConfigState::Created => println!("Configured SSH alias '{}'", request.alias),
        ConfigState::Existing => println!("SSH alias '{}' is already configured", request.alias),
    }

    Err("public-key installation is not implemented in this build yet".to_owned())
}
