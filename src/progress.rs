//! Lernstand, Einstellungen und lokale Speicherung (JSON, ohne Cloud).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct CharStat {
    pub heard: u32,
    pub correct: u32,
}

impl CharStat {
    pub fn rate(&self) -> f32 {
        if self.heard == 0 {
            0.0
        } else {
            self.correct as f32 / self.heard as f32
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionRecord {
    /// Unix-Zeit in Sekunden
    pub time: u64,
    pub lesson: usize,
    /// Lehrmethode: "koch" oder "cwa" (leer = alte Einträge)
    #[serde(default)]
    pub curriculum: String,
    pub mode: String,
    pub correct: u32,
    pub total: u32,
    pub passed: bool,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Progress {
    /// Höchste freigeschaltete Lektion der Koch-Methode (1-basiert)
    pub unlocked_lesson: usize,
    /// Höchste freigeschaltete Sitzung der CW-Academy-Methode (1-basiert)
    pub unlocked_cwa_lesson: usize,
    pub chars: BTreeMap<char, CharStat>,
    /// Verwechslungen als "gehört>getippt" -> Anzahl
    pub confusions: BTreeMap<String, u32>,
    pub sessions: Vec<SessionRecord>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            unlocked_lesson: 1,
            unlocked_cwa_lesson: 1,
            chars: BTreeMap::new(),
            confusions: BTreeMap::new(),
            sessions: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Settings {
    pub pitch_hz: f32,
    pub wpm: f32,
    pub eff_wpm: f32,
    pub items_per_session: usize,
    pub pass_percent: u32,
    /// Anzeigedauer der Rückmeldung in ms (0 = Weiter mit Eingabetaste)
    pub show_result_ms: u64,
    pub tolerant_decode: bool,
    /// Im TIPPEN-Modus automatisch prüfen, sobald ein Zeichen getippt wurde
    pub auto_check: bool,
    /// Eigene Zeichenfolge statt Koch-Lektion verwenden
    pub use_custom: bool,
    pub custom_chars: String,
    /// Aktive Lehrmethode: "koch" oder "cwa"
    pub curriculum: String,
    /// Tastenart für GEBEN: "straight" (Handtaste, beliebige Strg-Taste)
    /// oder "paddle" (Strg links = Punkt, Strg rechts = Strich)
    pub keyer_mode: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pitch_hz: 600.0,
            wpm: 20.0,
            eff_wpm: 10.0,
            items_per_session: 25,
            pass_percent: 90,
            show_result_ms: 1200,
            tolerant_decode: false,
            auto_check: true,
            use_custom: false,
            custom_chars: "KMRSU".into(),
            curriculum: "koch".into(),
            keyer_mode: "straight".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct SaveState {
    pub settings: Settings,
    pub progress: Progress,
}

impl Default for SaveState {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            progress: Progress::default(),
        }
    }
}

impl SaveState {
    /// Plattformabhängiges Konfigurationsverzeichnis (Linux: ~/.config,
    /// Windows: %APPDATA%, macOS: ~/Library/Application Support).
    fn config_dir() -> Option<PathBuf> {
        if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
            if !x.is_empty() {
                return Some(PathBuf::from(x));
            }
        }
        if let Some(a) = std::env::var_os("APPDATA") {
            if !a.is_empty() {
                return Some(PathBuf::from(a));
            }
        }
        if let Some(h) = std::env::var_os("HOME") {
            if !h.is_empty() {
                let home = PathBuf::from(h);
                let mac = home.join("Library/Application Support");
                if mac.is_dir() {
                    return Some(mac);
                }
                return Some(home.join(".config"));
            }
        }
        None
    }

    /// Speicherort: stabiles Konfigurationsverzeichnis (unabhängig davon,
    /// ob die App als Debug- oder Release-Build läuft).
    pub fn path() -> PathBuf {
        if let Some(cfg) = Self::config_dir() {
            let dir = cfg.join("morsetrainer");
            if std::fs::create_dir_all(&dir).is_ok() || dir.is_dir() {
                return dir.join("morsetrainer-daten.json");
            }
        }
        PathBuf::from("morsetrainer-daten.json")
    }

    /// Alter Speicherort (neben der Programmdatei), für die Migration.
    pub fn legacy_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.is_dir() {
                    return dir.join("morsetrainer-daten.json");
                }
            }
        }
        PathBuf::from("morsetrainer-daten.json")
    }

    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(state) => state,
                Err(e) => {
                    eprintln!(
                        "Hinweis: Lernstands-Datei {} konnte nicht gelesen werden ({e}). \
                         Es wird mit Standardwerten gestartet.",
                        path.display()
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Formatiert einen Unix-Zeitstempel als "JJJJ-MM-TT HH:MM" (lokale Zeit ohne externe Crates).
pub fn format_time(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86400) as i64;
    let secs_of_day = epoch_secs % 86400;
    // Zivilrechnung nach Howard Hinnant
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        y,
        m,
        d,
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60
    )
}

/// Aktuelle Unix-Zeit in Sekunden (UTC-basiert, reicht für Protokolleinträge).
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
