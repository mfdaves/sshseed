//! The deliberately linear host-onboarding workflow.

use crate::cli::SeedRequest;
use crate::config::{self, ConfigState, Paths};
use crate::openssh::{self, KeyState};

pub fn run(request: &SeedRequest) -> Result<(), String> {
    let paths = Paths::discover(&request.alias)?;
    openssh::preflight(request)?;
    config::ensure_layout(&paths)?;
    let initial_config = config::inspect(request, &paths)?;
    let key_state = openssh::ensure_key(&paths, &request.alias)?;

    match key_state {
        KeyState::Created => println!("Created {}", paths.private_key.display()),
        KeyState::Existing => println!("Using existing key {}", paths.private_key.display()),
    }

    if initial_config != ConfigState::Existing || key_state != KeyState::Existing {
        openssh::install_key(request, &paths)?;
    }

    let config_state = config::install(request, &paths)?;
    match config_state {
        ConfigState::Created => println!("Configured SSH alias '{}'", request.alias),
        ConfigState::Existing => println!("SSH alias '{}' is already configured", request.alias),
        ConfigState::Missing => unreachable!("install never returns Missing"),
    }

    openssh::validate_config(request, &paths)
        .map_err(|error| format!("SSH configuration check failed: {error}"))?;
    openssh::verify(&request.alias)?;
    println!("Ready. Connect with: ssh {}", request.alias);
    Ok(())
}
