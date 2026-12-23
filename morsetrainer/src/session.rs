//! Zustand einer Übungssitzung.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Gehörtes Zeichen eintippen
    Type,
    /// Gehörtes Zeichen mit der Taste geben
    Key,
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Mode::Type => "TIPPEN",
            Mode::Key => "GEBEN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Keine Sitzung aktiv
    Idle,
    /// Zeichen wird gehört / Antwort wird erwartet
    Item,
    /// Rückmeldung wird angezeigt
    Feedback,
    /// Sitzung abgeschlossen
    Done,
}

/// Hilfsfunktion: Zufallszahl ohne externe Crate (xorshift, zeitbasiert initialisiert).
pub fn rand_index(max: usize) -> usize {
    use std::cell::Cell;
    use std::time::{SystemTime, UNIX_EPOCH};
    thread_local! {
        static STATE: Cell<u64> = Cell::new(0);
    }
    STATE.with(|s| {
        let mut x = s.get();
        if x == 0 {
            x = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E3779B97F4A7C15)
                | 1;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        (x % max as u64) as usize
    })
}
