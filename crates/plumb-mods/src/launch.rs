//! Starting the game on a profile, and whether it runs.

use std::process::{Child, Command};

use anyhow::{Context as _, Result, bail};

use crate::{Install, Profile};

/// The final engine's process name.
const GAME_PROCESS: &str = "Sims2EP9.exe";

/// Starts the profile's game: through the install's `Sims2RPC.exe` when present, else its game
/// executable, from its folder. A profile other than the install's default runs on its own
/// user-data root with `-activeUserDataDir`.
pub fn launch(install: &Install, profile: &Profile) -> Result<Child> {
    if game_running() {
        bail!("The game is already running");
    }
    let exe = install
        .executable()
        .with_context(|| format!("No game executable found in {}", install.game_dir.display()))?;
    let mut command = Command::new(&exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    if profile.user_dir != install.user_dir {
        command.arg(format!("-activeUserDataDir:{}", profile.user_dir.display()));
    }
    command.spawn().with_context(|| format!("starting {}", exe.display()))
}

/// Whether a game process runs on this machine. Installs share the process name, so this can't
/// tell which install's game it is.
pub fn game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {GAME_PROCESS}"), "/NH", "/FO", "CSV"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_ascii_lowercase()
                    .contains(&GAME_PROCESS.to_ascii_lowercase())
            })
    }
    #[cfg(not(windows))]
    {
        false
    }
}
