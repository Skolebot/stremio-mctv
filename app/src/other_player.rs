//! Films in another program instead of here: VLC, mpv or MPC-HC, when Settings say so.

use std::path::PathBuf;

/// One of them: as Stremio's accounts call it, as people do, and its program.
pub(crate) struct Player {
    pub id: &'static str,
    pub name: &'static str,
    programs: &'static [&'static str],
    folders: &'static [&'static str],
}

const PLAYERS: [Player; 3] = [
    Player {
        id: "vlc",
        name: "VLC",
        programs: &["vlc"],
        folders: &["VideoLAN/VLC"],
    },
    Player {
        id: "mpv",
        name: "mpv",
        programs: &["mpv"],
        folders: &["mpv", "MPV Player"],
    },
    Player {
        id: "mpc-hc",
        name: "MPC-HC",
        programs: &["mpc-hc64", "mpc-hc"],
        folders: &["MPC-HC", "MPC-HC64", "K-Lite Codec Pack/MPC-HC64"],
    },
];

/// The one that's meant. The app's own player has no name here.
pub(crate) fn named(name: &str) -> Option<&'static Player> {
    PLAYERS
        .iter()
        .find(|player| player.id.eq_ignore_ascii_case(name.trim()))
}

/// Plays a link in the one that's chosen in Settings, or in the first there is.
pub(crate) fn play(chosen: Option<&str>, link: &str) -> Result<(), String> {
    chosen
        .and_then(named)
        .or_else(|| PLAYERS.iter().find(|player| player.program().is_some()))
        .ok_or_else(|| "VLC, mpv and MPC-HC aren’t installed on this PC.".to_owned())?
        .play(link)
}

impl Player {
    /// Its program, where installers put it, or where the system looks for programs.
    fn program(&self) -> Option<PathBuf> {
        let installed = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .flat_map(|root| self.folders.iter().map(move |folder| PathBuf::from(&root).join(folder)));
        let known = std::env::var_os("PATH").unwrap_or_default();
        installed
            .chain(std::env::split_paths(&known))
            .flat_map(|folder| {
                self.programs.iter().map(move |program| {
                    folder.join(program).with_extension(std::env::consts::EXE_EXTENSION)
                })
            })
            .find(|program| program.is_file())
    }

    /// Plays a link there. What went wrong, in words, if it didn't.
    pub(crate) fn play(&self, link: &str) -> Result<(), String> {
        let program = self
            .program()
            .ok_or_else(|| format!("{} isn’t installed on this PC.", self.name))?;
        // (Its own arguments begin with a dash. A link mustn't.)
        if !link.contains("://") {
            return Err("This source can’t be played in another app.".to_owned());
        }
        std::process::Command::new(program)
            .arg(link)
            .spawn()
            .map(drop)
            .map_err(|error| {
                tracing::warn!(player = self.id, %error, "the other player didn't start");
                format!("{} didn’t start.", self.name)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_found_by_both_names() {
        assert_eq!(named("VLC").map(|player| player.id), Some("vlc"));
        assert_eq!(named("vlc").map(|player| player.name), Some("VLC"));
        assert_eq!(named(" MPC-HC ").map(|player| player.id), Some("mpc-hc"));
        for own in ["", "Disabled", "built-in player", "IINA"] {
            assert!(named(own).is_none(), "{own}");
        }
        for player in &PLAYERS {
            assert!(player.id.eq_ignore_ascii_case(player.name));
        }
    }

    #[test]
    fn only_links_are_given_to_them() {
        let made_up = Player {
            id: "true",
            name: "True",
            programs: &["true"],
            folders: &[],
        };
        assert!(made_up.play("--fullscreen").is_err());
    }
}
