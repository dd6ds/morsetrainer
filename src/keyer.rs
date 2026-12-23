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

// ---------------------------------------------------------------------------
// Paddle-Keyer: Strg links = Punkt-Paddle, Strg rechts = Strich-Paddle.
// Jedes Element wird selbstständig zu Ende geführt (elektronischer Keyer);
// werden beide Paddles gehalten, wechseln Punkt und Strich ab (iambisch).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum PaddleEvent {
    Element,
    CharEnd(Option<char>),
}

#[derive(Default)]
pub struct PaddleKeyer {
    elements: String,
    active: Option<char>,
    element_end: f64,
    gap_end: f64,
    last_was_dit: bool,
}

impl PaddleKeyer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn elements(&self) -> &str {
        &self.elements
    }

    pub fn reset(&mut self) {
        self.elements.clear();
        self.active = None;
        self.gap_end = 0.0;
    }

    /// Läuft gerade ein Ton?
    pub fn tone_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn update(&mut self, dit_held: bool, dah_held: bool, now: f64, dit: f64) -> Vec<PaddleEvent> {
        let mut events = Vec::new();

        // Laufendes Element abschließen (Ton endet, Lücke beginnt).
        if let Some(el) = self.active.take() {
            if now < self.element_end {
                // Element klingt noch: Zustand zurücksetzen und weiterwarten.
                self.active = Some(el);
            } else {
                self.gap_end = self.element_end + dit;
                self.elements.push(el);
                events.push(PaddleEvent::Element);
            }
        }

        // Neues Element starten, wenn die Lücke vorbei ist und ein Paddle hält.
        if self.active.is_none() && now >= self.gap_end {
            let want = if dit_held && dah_held {
                // Beide Paddles: abwechselnd Punkt und Strich.
                if self.last_was_dit { '-' } else { '.' }
            } else if dit_held {
                '.'
            } else if dah_held {
                '-'
            } else {
                '\0'
            };
            if want != '\0' {
                self.active = Some(want);
                self.element_end = now + if want == '.' { dit } else { 3.0 * dit };
                self.last_was_dit = want == '.';
            }
        }

        // Zeichenende nach ausreichend langer Pause ohne gehaltenes Paddle.
        if !self.elements.is_empty()
            && self.active.is_none()
            && !dit_held
            && !dah_held
            && now > self.gap_end + 2.0 * dit
        {
            let decoded = crate::morse::char_of_morse(&self.elements);
            events.push(PaddleEvent::CharEnd(decoded));
            self.elements.clear();
        }

        events
    }
}
