//! The little the game remembers between runs, in a plain file in the user's
//! configuration directory. A missing or damaged file means the defaults, and
//! failing to write one is of no consequence.

use crate::{
    sound::{STEPS, Volumes},
    ui::{Interface, State},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Larger than any settings file; anything bigger is not ours.
const LARGEST: u64 = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub volumes: Volumes,
    /// The staff notes are switched off.
    pub notes_off: bool,
    pub interface: Interface,
}

/// Where the file lives, if the system says.
pub fn path() -> Option<PathBuf> {
    let set = |name| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        set("APPDATA")?
    } else if cfg!(target_os = "macos") {
        set("HOME")?.join("Library/Application Support")
    } else {
        set("XDG_CONFIG_HOME").or_else(|| Some(set("HOME")?.join(".config")))?
    };
    Some(base.join("Salient").join("settings.txt"))
}

/// Read `key = value` lines, keeping the default for whatever cannot be read.
pub fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let level = value.parse::<u8>().ok().filter(|&v| v <= STEPS);
        let switch = value.parse::<bool>().ok();
        let v = &mut settings.volumes;
        match key.trim() {
            "ambience" => v.ambience = level.unwrap_or(v.ambience),
            "events" => v.events = level.unwrap_or(v.events),
            "alarms" => v.alarms = level.unwrap_or(v.alarms),
            "muted" => v.muted = switch.unwrap_or(v.muted),
            "interface_size" => {
                let found = Interface::ALL
                    .iter()
                    .find(|i| i.1.eq_ignore_ascii_case(value));
                settings.interface = found.map_or(settings.interface, |i| i.0);
            }
            "staff_notes" => settings.notes_off = !switch.unwrap_or(!settings.notes_off),
            _ => {}
        }
    }
    settings
}

pub fn write(s: &Settings) -> String {
    let interface = Interface::ALL
        .iter()
        .find(|i| i.0 == s.interface)
        .map_or("Normal", |i| i.1);
    format!(
        "interface_size = {interface}\n\
         ambience = {}\nevents = {}\nalarms = {}\nmuted = {}\nstaff_notes = {}\n",
        s.volumes.ambience, s.volumes.events, s.volumes.alarms, s.volumes.muted, !s.notes_off
    )
}

pub fn load_from(path: &Path) -> Settings {
    let small = fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST);
    small
        .then(|| fs::read_to_string(path).ok())
        .flatten()
        .map_or_else(Settings::default, |text| parse(&text))
}

/// Write the whole file or leave the old one.
pub fn save_to(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = path.with_extension("new");
    fs::write(&draft, write(settings))?;
    fs::rename(&draft, path)
}

impl Settings {
    pub fn load() -> Settings {
        path().map_or_else(Settings::default, |p| load_from(&p))
    }

    pub fn save(&self) {
        if let Some(path) = path()
            && let Err(e) = save_to(&path, self)
        {
            eprintln!("Salient: settings not saved: {e}");
        }
    }

    pub fn of(state: &State) -> Settings {
        Settings {
            volumes: state.volumes,
            notes_off: state.notes.off,
            interface: state.interface,
        }
    }

    pub fn apply(&self, state: &mut State) {
        state.volumes = self.volumes;
        state.notes.off = self.notes_off;
        state.interface = self.interface;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        env::temp_dir().join(format!("salient-test-{}-{name}", std::process::id()))
    }

    #[test]
    fn settings_come_back_as_they_were_written() {
        let folder = scratch("round");
        let path = folder.join("deeper/settings.txt");
        let mut s = Settings::default();
        s.volumes.ambience = 0;
        s.volumes.alarms = 10;
        s.volumes.muted = true;
        s.notes_off = true;
        s.interface = Interface::Large;
        save_to(&path, &s).unwrap();
        assert_eq!(load_from(&path), s);
        // A second writing replaces the first.
        save_to(&path, &Settings::default()).unwrap();
        assert_eq!(load_from(&path), Settings::default());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_missing_or_damaged_file_is_harmless() {
        assert_eq!(load_from(&scratch("absent")), Settings::default());
        for bad in [
            "",
            "nonsense",
            "ambience=\u{0}\nevents=999\nmuted=perhaps\n",
        ] {
            assert_eq!(parse(bad), Settings::default(), "{bad:?}");
        }
        let kept = parse("events = 3\nalarms = -2\n");
        assert_eq!((kept.volumes.events, kept.volumes.alarms), (3, 8));
        let path = scratch("binary");
        fs::write(&path, [0xff, 0xfe, 0x00, 0x9f]).unwrap();
        assert_eq!(load_from(&path), Settings::default());
        fs::remove_file(path).unwrap();
    }
}
