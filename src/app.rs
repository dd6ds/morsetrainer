//! Die egui-Anwendung: Koch-Lektionen, TIPPEN- und GEBEN-Modus, Statistiken.

use crate::audio::AudioEngine;
use crate::keyer::{Keyer, KeyerEvent, PaddleEvent, PaddleKeyer};
use crate::morse::{self, Curriculum};
use crate::progress::{format_time, now_epoch, CharStat, SaveState, SessionRecord};
use crate::session::{rand_index, Mode, Phase};
use eframe::egui;
use eframe::egui::{Align, Color32, Layout, RichText};
use std::path::PathBuf;

pub struct MorseApp {
    state: SaveState,
    save_path: PathBuf,
    audio: Option<AudioEngine>,
    audio_err: Option<String>,
    save_err: Option<String>,

    mode: Mode,
    curriculum: Curriculum,
    lesson: usize,
    phase: Phase,

    current: char,
    typed: String,
    feedback: Option<(bool, char, char)>,
    feedback_until: f64,
    item_index: usize,
    session_correct: u32,
    session_total: u32,

    keyer: Keyer,
    paddle: PaddleKeyer,
    /// Zustand der linken/rechten Strg-Taste (VBand-Dongle, Paddles)
    ctrl_l: bool,
    ctrl_r: bool,
    /// Zuletzt gesehener Zustand für Übergangserkennung
    prev_ctrl_l: bool,
    prev_ctrl_r: bool,
    prev_shift: bool,
    /// Zeitstempel des Niederdrückens
    ctrl_l_t0: f64,
    ctrl_r_t0: f64,
    shift_t0: f64,
    /// Gemessene Niederdrückdauern (ms) für die Tastgeschwindigkeit
    key_durs: Vec<f64>,
    /// Protokoll der Tastenereignisse für den Eingabe-Test
    diag_log: Vec<String>,
    paddle_rect: Option<egui::Rect>,
    reset_confirm: bool,
    dirty: bool,
}

impl MorseApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let save_path = SaveState::path();
        // Lernstand laden; falls noch keine Datei im Konfigurationsverzeichnis
        // liegt, eine alte Datei neben der Programmdatei migrieren.
        let mut state = if save_path.exists() {
            SaveState::load(&save_path)
        } else {
            let legacy = SaveState::legacy_path();
            if legacy.exists() && legacy != save_path {
                SaveState::load(&legacy)
            } else {
                SaveState::load(&save_path)
            }
        };
        // Einstellungen gegen unsinnige Werte absichern
        state.settings.wpm = state.settings.wpm.clamp(5.0, 60.0);
        state.settings.eff_wpm = state.settings.eff_wpm.clamp(1.0, 60.0);
        state.settings.pitch_hz = state.settings.pitch_hz.clamp(200.0, 1200.0);
        state.settings.items_per_session = state.settings.items_per_session.clamp(5, 200);
        state.settings.pass_percent = state.settings.pass_percent.clamp(50, 100);
        let curriculum = match state.settings.curriculum.as_str() {
            "cwa" => Curriculum::Cwa,
            _ => Curriculum::Koch,
        };
        let lesson = match curriculum {
            Curriculum::Koch => state.progress.unlocked_lesson.clamp(1, curriculum.max_lesson()),
            Curriculum::Cwa => state.progress.unlocked_cwa_lesson.clamp(1, curriculum.max_lesson()),
        };

        let (audio, audio_err) = match AudioEngine::new() {
            Ok(a) => (Some(a), None),
            Err(e) => (None, Some(e)),
        };

        // Migration: ggf. geladenen alten Stand sofort im neuen Pfad ablegen.
        let save_err = state.save(&save_path).err().map(|e| e.to_string());

        Self {
            state,
            save_path,
            audio,
            audio_err,
            mode: Mode::Type,
            curriculum,
            lesson,
            phase: Phase::Idle,
            save_err,
            current: morse::KOCH[0],
            typed: String::new(),
            feedback: None,
            feedback_until: 0.0,
            item_index: 0,
            session_correct: 0,
            session_total: 0,
            keyer: Keyer::new(),
            paddle: PaddleKeyer::new(),
            ctrl_l: false,
            ctrl_r: false,
            prev_ctrl_l: false,
            prev_ctrl_r: false,
            prev_shift: false,
            ctrl_l_t0: 0.0,
            ctrl_r_t0: 0.0,
            shift_t0: 0.0,
            key_durs: Vec::new(),
            diag_log: Vec::new(),
            paddle_rect: None,
            reset_confirm: false,
            dirty: false,
        }
    }

    // ---------- Hilfsfunktionen ----------

    /// Höchste freigeschaltete Lektion der aktiven Methode (1-basiert).
    fn unlocked(&self) -> usize {
        let u = match self.curriculum {
            Curriculum::Koch => self.state.progress.unlocked_lesson,
            Curriculum::Cwa => self.state.progress.unlocked_cwa_lesson,
        };
        u.clamp(1, self.curriculum.max_lesson())
    }

    fn save(&mut self) {
        self.state.settings.curriculum = match self.curriculum {
            Curriculum::Koch => "koch".into(),
            Curriculum::Cwa => "cwa".into(),
        };
        match self.state.save(&self.save_path) {
            Ok(()) => self.save_err = None,
            Err(e) => {
                eprintln!("Speichern fehlgeschlagen: {e}");
                self.save_err = Some(e.to_string());
            }
        }
        self.dirty = false;
    }

    /// Eintrag ins Diagnose-Protokoll (neueste zuerst, max. 12).
    fn diag_push(&mut self, now: f64, msg: &str) {
        self.diag_log.insert(0, format!("{now:7.1}s  {msg}"));
        self.diag_log.truncate(12);
    }

    /// Niederdrückdauer für die Geschwindigkeitsmessung erfassen.
    /// Zählt jede Niederdrückdauer, in beiden Tastenarten und jedem Modus:
    /// Wer die Paddle-Seiten einzeln antippt (VBand), dessen Tipp-Rhythmus
    /// wird genauso gemessen wie bei der Handtaste.
    fn record_press(&mut self, ms: u64) {
        self.key_durs.push(ms as f64);
        if self.key_durs.len() > 60 {
            self.key_durs.remove(0);
        }
    }

    /// Tastgeschwindigkeit aus den gemessenen Dauern schätzen.
    /// Rückgabe: (WPM, mittlere Punktdauer ms, mittlere Strichdauer ms, Anzahl)
    /// Norm: Punkt = 1200/WPM Millisekunden.
    fn measured_wpm(&self) -> Option<(f32, f32, f32, usize)> {
        if self.key_durs.len() < 4 {
            return None;
        }
        let mut s = self.key_durs.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = s[s.len() / 2];
        // Kürzer als das 1,8-Fache des Median = Punkt, länger = Strich.
        let dits: Vec<f32> = s.iter().filter(|d| **d < med * 1.8).map(|d| *d as f32).collect();
        if dits.is_empty() {
            return None;
        }
        let dit = dits.iter().sum::<f32>() / dits.len() as f32;
        let dahs: Vec<f32> = s.iter().filter(|d| **d >= med * 1.8).map(|d| *d as f32).collect();
        let dah = if dahs.is_empty() { 0.0 } else { dahs.iter().sum::<f32>() / dahs.len() as f32 };
        Some((1200.0 / dit, dit, dah, self.key_durs.len()))
    }

    fn audio_playing(&self) -> bool {
        self.audio.as_ref().map(|a| a.is_playing()).unwrap_or(false)
    }

    fn play_char(&self, c: char) {
        if let Some(a) = &self.audio {
            let s = &self.state.settings;
            a.play_morse(&c.to_string(), s.pitch_hz, s.wpm, s.eff_wpm);
        }
    }

    /// Zeichenvorrat der aktuellen Übung (Koch-Lektion oder eigene Auswahl).
    fn current_charset(&self) -> Vec<char> {
        let source: Vec<char> = if self.state.settings.use_custom {
            self.state
                .settings
                .custom_chars
                .chars()
                .filter_map(|c| {
                    let u = c.to_ascii_uppercase();
                    if morse::morse_of(u).is_some() {
                        Some(u)
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            self.curriculum.lesson_chars(self.lesson)
        };
        let mut set: Vec<char> = Vec::new();
        for c in source {
            if !set.contains(&c) {
                set.push(c);
            }
        }
        if set.is_empty() {
            set = morse::lesson_chars(1);
        }
        set
    }

    fn start_session(&mut self) {
        self.item_index = 0;
        self.session_correct = 0;
        self.session_total = 0;
        self.feedback = None;
        self.next_item();
    }

    fn next_item(&mut self) {
        let charset = self.current_charset();
        let n = charset.len();
        // Das neueste Zeichen etwas häufiger einstreuen
        let idx = if n > 1 && rand_index(100) < 40 {
            n - 1
        } else {
            rand_index(n)
        };
        self.current = charset[idx];
        self.typed.clear();
        self.keyer.reset();
        self.paddle.reset();
        self.feedback = None;
        self.phase = Phase::Item;
        self.play_char(self.current);
    }

    fn submit(&mut self, answer: char, now: f64) {
        let correct = answer == self.current;
        self.item_index += 1;
        self.session_total += 1;
        if correct {
            self.session_correct += 1;
        }
        let st = self
            .state
            .progress
            .chars
            .entry(self.current)
            .or_insert_with(CharStat::default);
        st.heard += 1;
        if correct {
            st.correct += 1;
        }
        if !correct {
            let key = format!("{}>{}", self.current, answer);
            *self.state.progress.confusions.entry(key).or_insert(0) += 1;
        }
        self.feedback = Some((correct, self.current, answer));
        let ms = self.state.settings.show_result_ms;
        self.feedback_until = if ms > 0 {
            now + ms as f64 / 1000.0
        } else {
            f64::INFINITY
        };
        self.phase = Phase::Feedback;
        self.save();
    }

    /// Nach der Rückmeldung weitergehen.
    fn advance(&mut self) {
        if self.item_index >= self.state.settings.items_per_session {
            self.finish_session();
        } else {
            self.next_item();
        }
    }

    fn finish_session(&mut self) {
        let total = self.session_total.max(1);
        let accuracy = self.session_correct as f32 / total as f32;
        let passed =
            accuracy >= self.state.settings.pass_percent as f32 / 100.0 && self.session_correct > 0;
        let is_koch = !self.state.settings.use_custom;
        if passed && is_koch && self.lesson >= self.unlocked() {
            match self.curriculum {
                Curriculum::Koch => {
                    self.state.progress.unlocked_lesson =
                        (self.state.progress.unlocked_lesson + 1).min(morse::KOCH.len());
                }
                Curriculum::Cwa => {
                    self.state.progress.unlocked_cwa_lesson = (self.state.progress.unlocked_cwa_lesson
                        + 1)
                        .min(morse::CWA_SESSIONS.len());
                }
            }
        }
        self.state.progress.sessions.push(SessionRecord {
            time: now_epoch(),
            lesson: if is_koch { self.lesson } else { 0 },
            curriculum: match self.curriculum {
                Curriculum::Koch => "koch".into(),
                Curriculum::Cwa => "cwa".into(),
            },
            mode: self.mode.label().to_string(),
            correct: self.session_correct,
            total: self.session_total,
            passed,
        });
        if self.state.progress.sessions.len() > 30 {
            let drop = self.state.progress.sessions.len() - 30;
            self.state.progress.sessions.drain(0..drop);
        }
        self.phase = Phase::Done;
        self.save();
    }

    fn abort_session(&mut self) {
        if let Some(a) = &self.audio {
            a.stop();
        }
        self.phase = Phase::Idle;
        self.keyer.reset();
        self.paddle.reset();
        self.typed.clear();
    }

    // ---------- Eingabe ----------

    fn handle_input(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);

        let mut typed: Vec<char> = Vec::new();
        let mut enter = false;
        let mut backspace = false;
        let ctrl_down = ctx.input(|i| i.modifiers.ctrl);
        let shift_down = ctx.input(|i| i.modifiers.shift);
        // Einzelne Strg-Tasten verfolgen (egui >= 0.35 meldet sie als
        // Key-Ereignisse; VBand-Dongle: links = Punkt, rechts = Strich).
        let mut ctrl_l_evt: Option<bool> = None;
        let mut ctrl_r_evt: Option<bool> = None;
        ctx.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Text(s) => {
                        for c in s.chars() {
                            let u = c.to_ascii_uppercase();
                            if morse::morse_of(u).is_some() {
                                typed.push(u);
                            }
                        }
                    }
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        ..
                    } => enter = true,
                    egui::Event::Key {
                        key: egui::Key::Backspace,
                        pressed: true,
                        ..
                    } => backspace = true,
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed,
                        ..
                    } => {
                        // Physische Taste prüfen (Modifikatortasten stehen
                        // nur dort sicher zur Verfügung).
                        let phys = physical_key.unwrap_or(*key);
                        match phys {
                            egui::Key::ControlLeft => ctrl_l_evt = Some(*pressed),
                            egui::Key::ControlRight => ctrl_r_evt = Some(*pressed),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        });

        // Übergänge einzeln protokollieren (mit Haltedauer beim Loslassen).
        if let Some(p) = ctrl_l_evt {
            if p {
                self.ctrl_l_t0 = now;
                self.diag_push(now, "Strg links (Punkt): NIEDER");
            } else {
                let ms = ((now - self.ctrl_l_t0) * 1000.0).round() as u64;
                self.record_press(ms);
                self.diag_push(now, &format!("Strg links (Punkt): hoch ({ms} ms)"));
            }
            self.prev_ctrl_l = p;
            self.ctrl_l = p;
        }
        if let Some(p) = ctrl_r_evt {
            if p {
                self.ctrl_r_t0 = now;
                self.diag_push(now, "Strg rechts (Strich): NIEDER");
            } else {
                let ms = ((now - self.ctrl_r_t0) * 1000.0).round() as u64;
                self.record_press(ms);
                self.diag_push(now, &format!("Strg rechts (Strich): hoch ({ms} ms)"));
            }
            self.prev_ctrl_r = p;
            self.ctrl_r = p;
        }
        // Fallback über globalen Modifier-Zustand, falls die App den Fokus
        // hatte, als die Taste bereits gehalten wurde (kein Ereignis verpasst):
        if ctrl_down && !self.ctrl_l && !self.ctrl_r {
            // Unbekannte Seite: ohne Ereignis nicht unterscheidbar.
            self.ctrl_l = true;
            if !self.prev_ctrl_l {
                self.ctrl_l_t0 = now;
                self.diag_push(now, "Strg (Seite unbekannt, als Punkt): NIEDER");
                self.prev_ctrl_l = true;
            }
        } else if !ctrl_down && self.ctrl_l && ctrl_l_evt.is_none() {
            self.ctrl_l = false;
            if self.prev_ctrl_l {
                let ms = ((now - self.ctrl_l_t0) * 1000.0).round() as u64;
                self.record_press(ms);
                self.diag_push(now, &format!("Strg (Seite unbekannt): hoch ({ms} ms)"));
                self.prev_ctrl_l = false;
            }
        }
        if shift_down != self.prev_shift {
            if shift_down {
                self.shift_t0 = now;
                self.diag_push(now, "Umschalt (Strich): NIEDER");
            } else {
                let ms = ((now - self.shift_t0) * 1000.0).round() as u64;
                self.record_press(ms);
                self.diag_push(now, &format!("Umschalt (Strich): hoch ({ms} ms)"));
            }
            self.prev_shift = shift_down;
        }

        // Bildschirmtaste: Zeiger über dem Knopf und Taste gedrückt
        let screen_key = self.paddle_rect.map_or(false, |r| {
            ctx.input(|i| i.pointer.primary_down() && i.pointer.interact_pos().map(|p| r.contains(p)).unwrap_or(false))
        });

        let keying = self.mode == Mode::Key && self.phase == Phase::Item;
        let paddle_mode = self.state.settings.keyer_mode == "paddle";
        // Paddle: Strg links = Punkt, Strg rechts = Strich (VBand-Standard),
        // Umschalt als alternative Strich-Taste.
        let dit_held = self.ctrl_l || screen_key;
        let dah_held = self.ctrl_r || shift_down;
        let key_down = ctrl_down || self.ctrl_l || self.ctrl_r || shift_down || screen_key;
        let tone_on = if keying && paddle_mode {
            self.paddle.tone_active()
        } else {
            key_down
        };
        if let Some(a) = &self.audio {
            a.set_key_down(tone_on && keying);
            a.set_sidetone_pitch(self.state.settings.pitch_hz as u32);
        }

        // Wenn ein Eingabefeld (z. B. eigene Zeichenfolge) den Fokus hat,
        // keine Tastaturereignisse für die Übung verwerten.
        if ctx.egui_wants_keyboard_input() {
            typed.clear();
            enter = false;
            backspace = false;
        }

        match (self.mode, self.phase) {
            (Mode::Type, Phase::Item) => {
                if backspace {
                    self.typed.pop();
                }
                for c in typed {
                    self.typed = c.to_string();
                }
                let can_answer = !self.audio_playing();
                let auto = self.state.settings.auto_check;
                if can_answer && !self.typed.is_empty() && ((auto && self.typed.len() >= 1) || enter)
                {
                    let answer = self.typed.chars().next().unwrap_or('?');
                    self.submit(answer, now);
                }
            }
            (Mode::Key, Phase::Item) => {
                let dit = morse::dit_seconds(self.state.settings.wpm);
                if paddle_mode {
                    // Paddle-Modus: Elemente werden elektronisch erzeugt.
                    let events =
                        self.paddle
                            .update(dit_held, dah_held, now, dit);
                    for ev in events {
                        if let PaddleEvent::CharEnd(decoded) = ev {
                            let answer = decoded.unwrap_or('#');
                            self.paddle.reset();
                            self.submit(answer, now);
                            break;
                        }
                    }
                } else {
                    // Handtasten-Modus: Punkt/Strich über Haltedauer.
                    let tolerant = self.state.settings.tolerant_decode;
                    let events = self.keyer.update(key_down, now, dit, tolerant);
                    for ev in events {
                        if let KeyerEvent::CharEnd(decoded) = ev {
                            let answer = decoded.unwrap_or('#');
                            self.keyer.reset();
                            self.submit(answer, now);
                            break;
                        }
                    }
                }
            }
            (_, Phase::Feedback) => {
                self.keyer.reset();
                self.paddle.reset();
                if now >= self.feedback_until || (enter && self.feedback_until.is_infinite()) {
                    self.advance();
                }
            }
            _ => {
                self.keyer.reset();
                self.paddle.reset();
            }
        }

        if self.phase == Phase::Item || self.phase == Phase::Feedback {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    // ---------- UI ----------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("MorseTrainer").size(18.0).strong());
                ui.separator();
                ui.radio_value(&mut self.mode, Mode::Type, "TIPPEN");
                ui.radio_value(&mut self.mode, Mode::Key, "GEBEN");
                ui.separator();
                ui.label("Methode:");
                let rk = ui.radio_value(&mut self.curriculum, Curriculum::Koch, "Koch");
                let rc = ui.radio_value(&mut self.curriculum, Curriculum::Cwa, "CW Academy");
                if rk.changed() || rc.changed() {
                    self.dirty = true;
                }
                ui.separator();

                let use_custom = self.state.settings.use_custom;
                if !use_custom {
                    let unlocked = self.unlocked();
                    let word = morse::lesson_word(self.curriculum);
                    if ui.button("◀").clicked() && self.lesson > 1 {
                        self.lesson -= 1;
                    }
                    ui.label(
                        RichText::new(format!(
                            "{word} {}: {}",
                            self.lesson,
                            self.curriculum
                                .lesson_chars(self.lesson)
                                .iter()
                                .collect::<String>()
                        ))
                        .strong(),
                    );
                    if ui.button("▶").clicked() && self.lesson < unlocked {
                        self.lesson += 1;
                    }
                } else {
                    ui.label("Eigene Zeichen");
                }
                let rc = ui.checkbox(&mut self.state.settings.use_custom, "Eigene Auswahl");
                if rc.changed() {
                    self.dirty = true;
                }
                if self.state.settings.use_custom {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.state.settings.custom_chars)
                            .desired_width(140.0)
                            .hint_text("z. B. KMRSU"),
                    );
                    if r.changed() {
                        self.dirty = true;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.phase == Phase::Idle || self.phase == Phase::Done {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Üben ▶").size(15.0),
                                ),
                            )
                            .clicked()
                        {
                            self.start_session();
                        }
                    } else if ui.button("Abbrechen").clicked() {
                        self.abort_session();
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("side")
            .resizable(true)
            .default_size(340.0)
            .min_size(280.0)
            .max_size(520.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.settings_ui(ui);
                    ui.add_space(8.0);
                    self.input_test_ui(ui);
                    ui.add_space(8.0);
                    self.progress_ui(ui);
                    ui.add_space(8.0);
                    self.confusions_ui(ui);
                    ui.add_space(8.0);
                    self.sessions_ui(ui);
                    ui.add_space(8.0);
                    self.alphabet_ui(ui);
                    ui.add_space(8.0);
                    self.profile_ui(ui);
                });
            });
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("⚙ Einstellungen")
            .default_open(true)
            .show(ui, |ui| {
                let s = &mut self.state.settings;
                egui::Grid::new("settings").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                    ui.label("Tonhöhe (Hz)");
                    let r = ui.add(
                        egui::Slider::new(&mut s.pitch_hz, 200.0..=1200.0)
                            .text("Hz"),
                    );
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                    ui.label("Tempo (WPM)");
                    let r = ui.add(egui::Slider::new(&mut s.wpm, 5.0..=60.0).text("WPM"));
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                    ui.label("Effektiv (WPM)");
                    let r = ui.add(
                        egui::Slider::new(&mut s.eff_wpm, 1.0..=60.0)
                            .text("WPM"),
                    );
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                    ui.label("Aufgaben je Übung");
                    let r = ui.add(
                        egui::Slider::new(&mut s.items_per_session, 5..=200)
                            .text("Stück"),
                    );
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                    ui.label("Trefferquote für nächste Lektion");
                    let r = ui.add(
                        egui::Slider::new(&mut s.pass_percent, 50..=100)
                            .text("%"),
                    );
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                    ui.label("Ergebnis anzeigen (ms)");
                    let r = ui.add(
                        egui::Slider::new(&mut s.show_result_ms, 0..=5000u64)
                            .text("ms"),
                    );
                    ui.end_row();
                    if r.changed() {
                        self.dirty = true;
                    }
                });
                let s = &mut self.state.settings;
                let mut changed = false;
                changed |= ui
                    .checkbox(&mut s.tolerant_decode, "Tolerante Dekodierung (GEBEN)")
                    .changed();
                changed |= ui
                    .checkbox(&mut s.auto_check, "Im TIPPEN-Modus sofort prüfen")
                    .changed();
                if changed {
                    self.dirty = true;
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Tastenart (GEBEN):").strong());
                let straight = s.keyer_mode != "paddle";
                if ui
                    .radio(straight, "Handtaste (Strg-Taste halten)")
                    .clicked()
                {
                    s.keyer_mode = "straight".into();
                    self.dirty = true;
                }
                if ui
                    .radio(!straight, "Paddle (Strg links = Punkt, Strg rechts = Strich)")
                    .clicked()
                {
                    s.keyer_mode = "paddle".into();
                    self.dirty = true;
                }
                ui.small(
                    "VBand-Dongle: Punkt-Paddle sendet Strg links, Strich-Paddle \
                     Strg rechts (Werkseinstellung). Umschalt wirkt zusätzlich als \
                     Strich. Im Zweifel mit dem Tasten-Test prüfen, was ankommt.",
                );
                if self.curriculum == Curriculum::Cwa {
                    ui.add_space(6.0);
                    ui.small(
                        "CW-Academy-Empfehlung (Hörpraxis): 25 WPM, Farnsworth 6. \
                         Geben: 15 WPM. Pro-Zeichen-Eingabe: + = <AR>, = = <BT>/<BK>, * = <SK>.",
                    );
                }
                if self.audio_err.is_some() {
                    ui.add_space(4.0);
                    ui.colored_label(
                        Color32::from_rgb(180, 40, 40),
                        "Kein Audio möglich. Ton wird nicht ausgegeben.",
                    );
                }
            });
    }

    /// Eingabe-Test: zeigt live, welche Tastensignale ankommen
    /// (z. B. um einen VBand-Dongle oder ein Paddle zu prüfen).
    fn input_test_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CollapsingHeader::new("🔌 Tasten-Test")
            .default_open(false)
            .show(ui, |ui| {
                let ctrl_any = ctx.input(|i| i.modifiers.ctrl);
                let shift_any = ctx.input(|i| i.modifiers.shift);
                let on = Color32::from_rgb(0, 140, 60);
                let off = Color32::from_rgb(120, 120, 120);
                ui.horizontal(|ui| {
                    ui.label("Strg links (Punkt):");
                    ui.colored_label(
                        if self.ctrl_l { on } else { off },
                        if self.ctrl_l { "NIEDER" } else { "–" },
                    );
                    ui.label("  Strg rechts (Strich):");
                    ui.colored_label(
                        if self.ctrl_r { on } else { off },
                        if self.ctrl_r { "NIEDER" } else { "–" },
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Umschalt (Strich):");
                    ui.colored_label(
                        if shift_any { on } else { off },
                        if shift_any { "NIEDER" } else { "–" },
                    );
                    ui.label("  Strg (global):");
                    ui.colored_label(
                        if ctrl_any { on } else { off },
                        if ctrl_any { "NIEDER" } else { "–" },
                    );
                });
                ui.add_space(4.0);
                ui.small(
                    "Halte deine Taste bzw. dein Paddle: wenn hier kein NIEDER \
                     erscheint, erreicht das Signal die App nicht (Fokus der App? \
                     Dongle-Modus auf Tastatur/Strg gestellt?).",
                );
                ui.add_space(6.0);
                ui.label(RichText::new("⏱️ Tastgeschwindigkeit (Handtaste):").strong());
                if let Some((wpm, dit, dah, n)) = self.measured_wpm() {
                    ui.label(format!(
                        "≈ {wpm:.1} WPM gemessen  (Einstellung: {} WPM)",
                        self.state.settings.wpm
                    ));
                    ui.small(format!(
                        "Punkt: {dit:.0} ms   Strich: {dah:.0} ms   aus {n} Niederdrücken"
                    ));
                } else {
                    ui.small(
                        "Sende im GEBEN-Modus mit Handtaste ein paar Zeichen, dann erscheint hier deine wirklich getippte Geschwindigkeit.",
                    );
                }
                if !self.key_durs.is_empty() && ui.button("Messung zurücksetzen").clicked() {
                    self.key_durs.clear();
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Ereignisprotokoll:").strong());
                if self.diag_log.is_empty() {
                    ui.small("Noch keine Ereignisse.");
                }
                for line in &self.diag_log {
                    ui.monospace(line.clone());
                }
                if ui.button("Protokoll löschen").clicked() {
                    self.diag_log.clear();
                }
            });
    }

    fn progress_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("📊 Fortschritt (Treffer je Zeichen)")
            .default_open(true)
            .show(ui, |ui| {
                let unlocked = self.unlocked();
                ui.label(format!(
                    "Freigeschaltet: {} {unlocked} von {} ({})",
                    morse::lesson_word(self.curriculum),
                    self.curriculum.max_lesson(),
                    self.curriculum.label()
                ));
                ui.add_space(4.0);
                egui::Grid::new("charstats").num_columns(4).striped(true).show(ui, |ui| {
                    let chars: Vec<char> = self.curriculum.lesson_chars(unlocked);
                    for c in chars {
                        if let Some(st) = self.state.progress.chars.get(&c) {
                            let pct = st.rate();
                            let color = if pct >= 0.9 {
                                Color32::from_rgb(0, 140, 60)
                            } else if pct >= 0.7 {
                                Color32::from_rgb(200, 140, 0)
                            } else {
                                Color32::from_rgb(180, 40, 40)
                            };
                            ui.label(RichText::new(c.to_string()).size(16.0).strong());
                            ui.add(
                                egui::ProgressBar::new(pct)
                                    .text(format!("{}/{}", st.correct, st.heard))
                                    .desired_width(90.0),
                            );
                            ui.colored_label(color, format!("{:.0}%", pct * 100.0));
                            ui.label(morse::morse_of(c).unwrap_or(""));
                            ui.end_row();
                        }
                    }
                });
            });
    }

    fn confusions_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("🔁 Häufige Verwechslungen")
            .default_open(false)
            .show(ui, |ui| {
                let mut list: Vec<(String, u32)> =
                    self.state.progress.confusions.clone().into_iter().collect();
                list.sort_by(|a, b| b.1.cmp(&a.1));
                if list.is_empty() {
                    ui.label("Noch keine Daten. Übe erst ein paar Runden.");
                }
                for (k, n) in list.iter().take(12) {
                    let (heard, typed) = k.split_once('>').unwrap_or((k, "?"));
                    ui.label(format!("{heard} verwechselt mit {typed}: {n}×"));
                }
            });
    }

    fn sessions_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("🕘 Letzte Übungen")
            .default_open(false)
            .show(ui, |ui| {
                if self.state.progress.sessions.is_empty() {
                    ui.label("Noch keine Übungen gespeichert.");
                }
                egui::Grid::new("sessions").num_columns(4).striped(true).show(ui, |ui| {
                    for s in self.state.progress.sessions.iter().rev().take(10) {
                        ui.label(format!("{} UTC", format_time(s.time)));
                        ui.label(if s.lesson > 0 {
                            format!(
                                "{} {}",
                                if s.curriculum == "cwa" { "Sitzung" } else { "Lektion" },
                                s.lesson
                            )
                        } else {
                            "Eigene Zeichen".into()
                        });
                        ui.label(format!("{}: {}/{}", s.mode, s.correct, s.total));
                        ui.label(if s.passed { "bestanden" } else { "wiederholen" });
                        ui.end_row();
                    }
                });
            });
    }

    fn alphabet_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("🔤 Morsealphabet")
            .default_open(false)
            .show(ui, |ui| {
                let n = self.unlocked();
                let all = self.curriculum.all_chars();
                egui::Grid::new("alphabet").num_columns(4).striped(true).show(ui, |ui| {
                    for (i, c) in all.iter().enumerate() {
                        let known = i < self.curriculum.lesson_chars(n).len();
                        ui.label(RichText::new(c.to_string()).strong().color(if known {
                            Color32::from_rgb(0, 0, 0)
                        } else {
                            Color32::from_rgb(160, 160, 160)
                        }));
                        ui.label(
                            RichText::new(morse::morse_of(*c).unwrap_or(""))
                                .color(if known {
                                    Color32::from_rgb(0, 0, 0)
                                } else {
                                    Color32::from_rgb(160, 160, 160)
                                }),
                        );
                        ui.end_row();
                    }
                });
            });
    }

    fn profile_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("💾 Profil")
            .default_open(false)
            .show(ui, |ui| {
                ui.label("Der Lernstand wird automatisch lokal gespeichert:");
                ui.monospace(self.save_path.display().to_string());
                if let Some(err) = &self.save_err {
                    ui.colored_label(
                        Color32::from_rgb(180, 40, 40),
                        format!("Speichern fehlgeschlagen: {err}"),
                    );
                }
                ui.add_space(4.0);
                if self.dirty {
                    self.save();
                }
                if self.reset_confirm {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Wirklich alles löschen? Nochmal klicken")
                                    .color(Color32::from_rgb(180, 40, 40)),
                            ),
                        )
                        .clicked()
                    {
                        self.state.progress = Default::default();
                        self.lesson = 1;
                        self.reset_confirm = false;
                        self.save();
                    }
                    if ui.button("Doch nicht").clicked() {
                        self.reset_confirm = false;
                    }
                } else if ui.button("Lernstand zurücksetzen").clicked() {
                    self.reset_confirm = true;
                }
                ui.add_space(6.0);
                ui.small("MorseTrainer läuft komplett offline. Der Lernstand verlässt diesen Rechner nicht.");
            });
    }

    /// Anzeige der gemessenen Gebegeschwindigkeit im Hauptfenster.
    fn speed_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.separator();
        let ziel = self.state.settings.wpm;
        let paddle = self.state.settings.keyer_mode == "paddle";
        match self.measured_wpm() {
            Some((wpm, dit, dah, n)) => {
                let farbe = if (wpm - ziel).abs() <= ziel * 0.15 {
                    Color32::from_rgb(0, 140, 60)
                } else {
                    Color32::from_rgb(200, 120, 0)
                };
                ui.label(
                    RichText::new(format!("Dein Gebetempo: ≈ {wpm:.1} WPM"))
                        .size(24.0)
                        .strong()
                        .color(farbe),
                );
                ui.small(format!(
                    "Punkt ≈ {dit:.0} ms · Strich ≈ {dah:.0} ms · {n} Tastendrücke · Ziel: {ziel:.0} WPM"
                ));
                if paddle {
                    ui.small(
                        "Paddle-Keyer ergänzt gehaltene Elemente selbst auf die eingestellte Länge. Die Messung oben zeigt deinen eigenen Tipp-Rhythmus.",
                    );
                }
                if ui.button("Messung zurücksetzen").clicked() {
                    self.key_durs.clear();
                }
            }
            None => {
                if paddle {
                    ui.label(
                        RichText::new(format!("Gegangen mit: {ziel:.0} WPM (Paddle-Keyer, eingestellt)"))
                            .size(18.0)
                            .strong(),
                    );
                } else {
                    ui.label(
                        RichText::new("Dein Gebetempo: …")
                            .size(18.0)
                            .weak(),
                    );
                }
                ui.small(
                    "Tippe ein paar Punkte und Striche (Strg links / Strg rechts oder Umschalt), dann steht hier deine gemessene Geschwindigkeit in WPM.",
                );
            }
        }
    }

    fn central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            match self.phase {
                Phase::Idle => self.ui_idle(ui),
                Phase::Item => self.ui_item(ui),
                Phase::Feedback => self.ui_feedback(ui),
                Phase::Done => self.ui_done(ui),
            }
            self.speed_ui(ui);
        });
    }

    fn ui_idle(&mut self, ui: &mut egui::Ui) {
        let mode = self.mode;
        let lesson = self.lesson;
        let use_custom = self.state.settings.use_custom;
        let charset: String = self.current_charset().iter().collect::<String>();
        ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
            ui.add_space(ui.available_height() * 0.18);
            ui.heading("Morsen nach Gehör lernen");
            ui.add_space(8.0);
            ui.label(RichText::new(format!(
                "Modus: {}   ·   Methode: {}   ·   {}",
                mode.label(),
                self.curriculum.label(),
                if use_custom {
                    format!("Eigene Zeichen: {charset}")
                } else {
                    format!("{} {lesson}: {}", morse::lesson_word(self.curriculum), charset)
                }
            ))
            .size(17.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new(match mode {
                    Mode::Type => "Höre das Zeichen und tippe es ein.",
                    Mode::Key => "Höre das Zeichen und gib es mit der Taste zurück: Strg links halten (oder Bildschirmtaste).",
                })
                .weak()
                .size(15.0),
            );
            ui.add_space(16.0);
            let btn = ui.add_sized(
                [220.0, 54.0],
                egui::Button::new(RichText::new("Üben starten").size(20.0)),
            );
            if btn.clicked() {
                self.start_session();
            }
            ui.add_space(10.0);
            ui.small("Mit jeder bestandenen Lektion kommt ein neues Zeichen dazu (Koch-Methode).");
        });
    }

    fn ui_item(&mut self, ui: &mut egui::Ui) {
        let total = self.state.settings.items_per_session;
        let idx = self.item_index + 1;
        ui.add(
            egui::ProgressBar::new(idx as f32 / total as f32)
                .text(format!("Aufgabe {idx} / {total}   ·   Richtig: {}", self.session_correct)),
        );
        ui.add_space(16.0);

        ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
            ui.add_space(ui.available_height() * 0.06);

            match self.mode {
                Mode::Type => {
                    ui.label(RichText::new("Höre …").weak().size(20.0));
                    ui.add_space(10.0);
                    let shown = if self.audio_playing() {
                        "…".to_string()
                    } else {
                        self.typed.clone()
                    };
                    ui.label(RichText::new(if shown.is_empty() { "_" } else { &shown }).size(72.0));
                    ui.add_space(10.0);
                    ui.small(if self.state.settings.auto_check {
                        "Tippe das gehörte Zeichen (Enter nur bei ausgeschalteter Sofortprüfung)"
                    } else {
                        "Tippe das gehörte Zeichen und drücke Enter"
                    });
                }
                Mode::Key => {
                    ui.label(RichText::new("Höre und gib zurück").weak().size(20.0));
                    ui.add_space(12.0);
                    let elements = if self.state.settings.keyer_mode == "paddle" {
                        self.paddle.elements().to_string()
                    } else {
                        self.keyer.elements().to_string()
                    };
                    ui.label(
                        RichText::new(if elements.is_empty() { "_" } else { &elements }).size(72.0),
                    );
                    ui.add_space(12.0);
                    // Bildschirmtaste (Handtaste)
                    let btn = ui.add_sized(
                        [240.0, 120.0],
                        egui::Button::new(RichText::new("TASTE\n(drücken und halten)").size(16.0)),
                    );
                    self.paddle_rect = Some(btn.rect);
                    ui.add_space(6.0);
                    ui.small(if self.state.settings.keyer_mode == "paddle" {
                        "Paddle: Strg links = Punkt, Strg rechts = Strich. \
                         Nach einer Pause ohne Paddle wird das Zeichen gewertet."
                    } else {
                        "Strg-Taste halten oder die Bildschirmtaste gedrückt halten. \
                         Nach einer Pause wird das Zeichen gewertet."
                    });
                }
            }

            ui.add_space(20.0);
            ui.horizontal(|ui| {
                if ui.button("Nochmal hören").clicked() {
                    self.play_char(self.current);
                    self.typed.clear();
                    self.keyer.reset();
                    self.paddle.reset();
                }
                if ui.button("Überspringen").clicked() {
                    self.submit('#', ui.input(|i| i.time));
                }
                if ui.button("Abbrechen").clicked() {
                    self.abort_session();
                }
            });
        });
    }

    fn ui_feedback(&mut self, ui: &mut egui::Ui) {
        let total = self.state.settings.items_per_session;
        let idx = self.item_index.min(total);
        ui.add(
            egui::ProgressBar::new(idx as f32 / total as f32)
                .text(format!("Aufgabe {idx} / {total}   ·   Richtig: {}", self.session_correct)),
        );
        ui.add_space(16.0);
        let (correct, expected, given) = self.feedback.unwrap_or((true, self.current, self.current));
        let code = morse::morse_of(expected).unwrap_or("");
        ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
            ui.add_space(ui.available_height() * 0.08);
            if correct {
                ui.label(
                    RichText::new("Richtig!")
                        .size(48.0)
                        .strong()
                        .color(Color32::from_rgb(0, 140, 60)),
                );
                ui.label(RichText::new(format!("{expected}  {code}")).size(28.0));
            } else {
                ui.label(
                    RichText::new("Leider falsch")
                        .size(40.0)
                        .strong()
                        .color(Color32::from_rgb(180, 40, 40)),
                );
                ui.label(
                    RichText::new(format!("Du hast {given} getippt, es war {expected}  {code}"))
                        .size(26.0),
                );
            }
            ui.add_space(10.0);
            if self.feedback_until.is_infinite() {
                ui.label(RichText::new("Eingabetaste: weiter").weak());
            }
            ui.add_space(12.0);
            if ui.button("Nochmal hören").clicked() {
                self.play_char(expected);
            }
        });
    }

    fn ui_done(&mut self, ui: &mut egui::Ui) {
        let total = self.session_total.max(1);
        let pct = self.session_correct as f32 / total as f32 * 100.0;
        let passed = pct >= self.state.settings.pass_percent as f32;
        let is_koch = !self.state.settings.use_custom;
        let unlocked = self.unlocked();
        ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
            ui.add_space(ui.available_height() * 0.12);
            ui.label(
                RichText::new(format!("{} / {}", self.session_correct, total)).size(48.0).strong(),
            );
            ui.label(
                RichText::new(format!("{pct:.0} %"))
                    .size(30.0)
                    .color(if passed {
                        Color32::from_rgb(0, 140, 60)
                    } else {
                        Color32::from_rgb(180, 40, 40)
                    }),
            );
            ui.add_space(8.0);
            if passed {
                ui.label(
                    RichText::new(format!(
                        "{} bestanden, gut gemacht!",
                        morse::lesson_word(self.curriculum)
                    ))
                    .size(20.0),
                );
                if is_koch && unlocked <= self.curriculum.max_lesson() {
                    let new_chars: String =
                        self.curriculum.new_chars(unlocked).iter().collect::<String>();
                    let codes: Vec<String> = self
                        .curriculum
                        .new_chars(unlocked)
                        .iter()
                        .map(|c| morse::morse_of(*c).unwrap_or("").to_string())
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "Neu ab jetzt: {new_chars}  ({})",
                            codes.join(" ")
                        ))
                        .size(18.0),
                    );
                }
            } else {
                ui.label(
                    RichText::new("Noch nicht ganz. Übe die Lektion einfach nochmal.")
                        .size(18.0),
                );
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if ui.button("Nochmal üben").clicked() {
                    self.start_session();
                }
                if passed && is_koch && self.lesson < unlocked {
                    if ui.button("Nächste Lektion ▶").clicked() {
                        self.lesson += 1;
                        self.start_session();
                    }
                }
            });
        });
    }
}

impl eframe::App for MorseApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let before = (self.mode, self.curriculum, self.lesson, self.state.settings.use_custom);
        self.handle_input(&ctx);
        self.top_bar(ui);
        self.side_panel(ui);
        self.central_panel(ui);
        // Wechsel von Modus/Methode/Lektion mitten in der Übung bricht die Sitzung ab.
        let after = (self.mode, self.curriculum, self.lesson, self.state.settings.use_custom);
        if before != after && self.phase != Phase::Idle {
            self.abort_session();
        }
        // Bei Methodenwechsel die gewählte Lektion an die freigeschaltete Lektion angleichen.
        if before.1 != after.1 {
            self.lesson = self.unlocked();
        }
        if self.dirty {
            self.save();
        }
    }
}
