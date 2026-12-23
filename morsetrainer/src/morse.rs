//! Morse-Zeichentabelle, Koch-Lektionen und Audio-Synthese.

/// Klassische Koch-Zeichenfolge: jede Lektion fügt ein Zeichen hinzu.
pub const KOCH: [char; 40] = [
    'K', 'M', 'R', 'S', 'U', 'A', 'P', 'T', 'L', 'O', 'W', 'I', '.', 'N', 'J', 'E', 'F', '0',
    'Y', 'V', 'G', '5', '/', 'Q', '9', 'Z', 'H', '3', '8', 'B', '?', '4', '2', '7', 'C', '1',
    '6', ',', 'D', 'X',
];

/// Zeichenfolge der Lektion `lesson` (1-basiert). Lektion 1 = "KM".
pub fn lesson_chars(lesson: usize) -> Vec<char> {
    KOCH.iter().take(lesson.min(KOCH.len())).copied().collect()
}

/// CW-Academy-Anfängerkurs (Beginner Curriculum, cwops.org, Version 4.2.8.1):
/// 10 Sitzungen, jede führt mehrere Zeichen gleichzeitig ein.
/// Pro-Zeichen-Abbildung: '+' = <AR>, '=' = <BT>/<BK> (gleicher Klang),
/// '*' = <SK>. Damit deckt der Kurs 43 unterscheidbare Zeichen ab.
pub const CWA_SESSIONS: [&[char]; 10] = [
    &['A', 'E', 'N', 'T'],
    &['I', 'O', 'S', '1', '4'],
    &['D', 'H', 'L', 'R', '2', '5'],
    &['U', 'C'],
    &['M', 'W', '3', '6', '?'],
    &['F', 'Y', ','],
    &['G', 'P', 'Q', '7', '9', '/'],
    &['B', 'V', '+'],
    &['J', 'K', '0', '8', '='],
    &['X', 'Z', '.', '*'],
];

/// Alle Zeichen der CWA-Sitzungen 1..=`lesson` (1-basiert).
pub fn cwa_lesson_chars(lesson: usize) -> Vec<char> {
    CWA_SESSIONS
        .iter()
        .take(lesson.min(CWA_SESSIONS.len()))
        .flat_map(|s| s.iter().copied())
        .collect()
}

/// Titelpräfix der Lehrmethode.
pub fn lesson_word(curriculum: Curriculum) -> &'static str {
    match curriculum {
        Curriculum::Koch => "Lektion",
        Curriculum::Cwa => "Sitzung",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curriculum {
    Koch,
    Cwa,
}

impl Curriculum {
    pub fn label(&self) -> &'static str {
        match self {
            Curriculum::Koch => "Koch",
            Curriculum::Cwa => "CW Academy",
        }
    }

    pub fn max_lesson(&self) -> usize {
        match self {
            Curriculum::Koch => KOCH.len(),
            Curriculum::Cwa => CWA_SESSIONS.len(),
        }
    }

    pub fn lesson_chars(&self, lesson: usize) -> Vec<char> {
        match self {
            Curriculum::Koch => lesson_chars(lesson),
            Curriculum::Cwa => cwa_lesson_chars(lesson),
        }
    }

    /// Reihenfolge aller Zeichen der Methode (für das Morsealphabet).
    pub fn all_chars(&self) -> Vec<char> {
        self.lesson_chars(self.max_lesson())
    }

    /// Nur die NEUEN Zeichen der Lektion `lesson` (1-basiert).
    pub fn new_chars(&self, lesson: usize) -> Vec<char> {
        match self {
            Curriculum::Koch => lesson_chars(lesson).last().copied().into_iter().collect(),
            Curriculum::Cwa => CWA_SESSIONS[(lesson.clamp(1, CWA_SESSIONS.len())) - 1].to_vec(),
        }
    }
}

/// Morsecode eines Zeichens, z. B. 'A' -> ".-"
pub fn morse_of(c: char) -> Option<&'static str> {
    Some(match c.to_ascii_uppercase() {
        'A' => ".-",
        'B' => "-...",
        'C' => "-.-.",
        'D' => "-..",
        'E' => ".",
        'F' => "..-.",
        'G' => "--.",
        'H' => "....",
        'I' => "..",
        'J' => ".---",
        'K' => "-.-",
        'L' => ".-..",
        'M' => "--",
        'N' => "-.",
        'O' => "---",
        'P' => ".--.",
        'Q' => "--.-",
        'R' => ".-.",
        'S' => "...",
        'T' => "-",
        'U' => "..-",
        'V' => "...-",
        'W' => ".--",
        'X' => "-..-",
        'Y' => "-.--",
        'Z' => "--..",
        '0' => "-----",
        '1' => ".----",
        '2' => "..---",
        '3' => "...--",
        '4' => "....-",
        '5' => ".....",
        '6' => "-....",
        '7' => "--...",
        '8' => "---..",
        '9' => "----.",
        '.' => ".-.-.-",
        ',' => "--..--",
        '?' => "..--..",
        '/' => "-..-.",
        '=' => "-...-",  // <BT> und <BK> (identischer Klang)
        '+' => ".-.-.",  // <AR>
        '*' => "...-.-", // <SK>
        '@' => ".--.-.",
        _ => return None,
    })
}

/// Umkehrung: Morsecode (z. B. ".-") -> Zeichen.
pub fn char_of_morse(code: &str) -> Option<char> {
    for c in KOCH
        .iter()
        .chain(['+', '=', '*', '@'].iter())
    {
        if let Some(m) = morse_of(*c) {
            if m == code {
                return Some(*c);
            }
        }
    }
    None
}

/// Dauer eines Dits in Sekunden (PARIS-Standard: 1.2/WPM).
pub fn dit_seconds(wpm: f32) -> f64 {
    (1.2 / wpm.clamp(1.0, 100.0)) as f64
}

/// Erzeugt eine Hüllkurven-geglättete Sinuswelle der Länge `secs`.
fn tone(buf: &mut Vec<f32>, secs: f64, pitch: f32, sample_rate: f32) {
    let n = (secs * sample_rate as f64).round() as usize;
    let ramp = (0.004 * sample_rate as f64) as usize; // 4 ms Attack/Release
    for i in 0..n {
        let t = i as f64 / sample_rate as f64;
        let mut env = 1.0f32;
        if i < ramp {
            env = i as f32 / ramp as f32;
        } else if i + ramp >= n {
            env = ((n - i) as f32 / ramp as f32).clamp(0.0, 1.0);
        }
        let s = (2.0 * std::f64::consts::PI * pitch as f64 * t).sin() as f32;
        buf.push(0.55 * env * s);
    }
}

/// Synthetisiert Morse-Audio für einen Text.
/// `wpm` bestimmt das Zeichentempo, `eff_wpm` die effektive Geschwindigkeit
/// (Abstand zwischen den Zeichen, Farnsworth-Methode).
pub fn synth_morse(text: &str, pitch: f32, wpm: f32, eff_wpm: f32, sample_rate: f32) -> Vec<f32> {
    let dit = dit_seconds(wpm);
    let dah = 3.0 * dit;
    // Farnsworth: effektiver Dit entscheidet über die Zeichenpausen.
    let dit_eff = dit_seconds(eff_wpm.min(wpm.max(1.0)).max(1.0));
    let char_gap = 3.0 * dit_eff;
    let word_gap = 7.0 * dit_eff;

    let mut buf = Vec::new();
    let mut first = true;
    for word in text.split_whitespace() {
        if !first {
            // Wortpause bereits über die letzten Zeichenpause hinaus
            let extra = word_gap - char_gap;
            if extra > 0.0 {
                let n = (extra * sample_rate as f64).round() as usize;
                buf.resize(buf.len() + n, 0.0);
            }
        }
        for c in word.chars() {
            if !first {
                let n = (char_gap * sample_rate as f64).round() as usize;
                buf.resize(buf.len() + n, 0.0);
            }
            first = false;
            let code = match morse_of(c) {
                Some(m) => m,
                None => continue,
            };
            for (i, el) in code.chars().enumerate() {
                if i > 0 {
                    let n = (dit * sample_rate as f64).round() as usize;
                    buf.resize(buf.len() + n, 0.0);
                }
                match el {
                    '.' => tone(&mut buf, dit, pitch, sample_rate),
                    _ => tone(&mut buf, dah, pitch, sample_rate),
                }
            }
        }
    }
    buf
}
