//! Dekodierung von Handtasten-Eingaben (GEBEN) über Zeitmessung.

use crate::morse;

#[derive(Debug, Clone)]
pub enum KeyerEvent {
    /// Ein Element (Punkt oder Strich) wurde erkannt.
    Element,
    /// Ein Zeichen ist abgeschlossen (mit dekodiertem Zeichen, falls bekannt).
    CharEnd(Option<char>),
}

#[derive(Default)]
pub struct Keyer {
    pressed: bool,
    press_start: f64,
    last_release: f64,
    elements: String,
}

impl Keyer {
    pub fn new() -> Self {
        Self {
            pressed: false,
            press_start: 0.0,
            last_release: 0.0,
            elements: String::new(),
        }
    }

    /// Aktuell gesammelte Elemente als String (für die Anzeige).
    pub fn elements(&self) -> &str {
        &self.elements
    }

    pub fn reset(&mut self) {
        self.elements.clear();
        self.pressed = false;
    }

    /// Verarbeitet den Tastenzustand. Liefert erkannte Ereignisse.
    /// `dit` = Dauer eines Punkts in Sekunden, `now` = aktueller Zeitstempel.
    pub fn update(&mut self, key_down: bool, now: f64, dit: f64, tolerant: bool) -> Vec<KeyerEvent> {
        let mut events = Vec::new();
        let elem_thr = if tolerant { 2.0 * dit } else { 1.5 * dit };
        let char_thr = if tolerant { 2.0 * dit } else { 3.0 * dit };

        if key_down && !self.pressed {
            self.pressed = true;
            self.press_start = now;
        } else if !key_down && self.pressed {
            self.pressed = false;
            let dur = now - self.press_start;
            let el = if dur < elem_thr { '.' } else { '-' };
            self.elements.push(el);
            self.last_release = now;
            events.push(KeyerEvent::Element);
        }

        // Zeichenende bei ausreichend langer Pause erkennen.
        if !key_down && !self.elements.is_empty() && now - self.last_release > char_thr {
            let decoded = morse::char_of_morse(&self.elements);
            events.push(KeyerEvent::CharEnd(decoded));
            self.elements.clear();
        }

        events
    }
}
