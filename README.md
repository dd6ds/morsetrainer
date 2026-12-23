# MorseTrainer (Rust, offline)

Ein lokaler Morse-Trainer nach dem Vorbild von <https://cw.openshack.com/de/morsetrainer/>
(Koch-Methode, "Learn CW by ear"). Die App läuft **vollständig offline**: kein
Netzwerkzugriff, keine Cloud. Der Lernstand wird als JSON-Datei im
Konfigurationsverzeichnis gespeichert (Linux: `~/.config/morsetrainer/`,
Windows: `%APPDATA%\morsetrainer\`, macOS: `~/Library/Application Support/morsetrainer/`),
unabhängig davon, ob die App als Debug- oder Release-Build läuft. Eine alte
Datei neben der Programmdatei wird beim Start automatisch übernommen.

## Funktionen

- **Zwei Lehrmethoden** (oben in der Leiste umschaltbar):
  - **Koch-Methode**: Start mit K und M, mit jeder bestandenen Lektion kommt ein
    neues Zeichen dazu (40 Zeichen: Buchstaben, Ziffern, Satzzeichen).
  - **CW Academy (Anfängerkurs)**: 10 Sitzungen exakt nach dem offiziellen
    Beginner-Curriculum der CW Academy (cwops.org, Version 4.2.8.1). Jede
    Sitzung führt mehrere Zeichen gleichzeitig ein:
    1. A E N T · 2. I O S 1 4 · 3. D H L R 2 5 · 4. U C · 5. M W 3 6 ?
    6. F Y , · 7. G P Q 7 9 / · 8. B V <AR> · 9. J K 0 8 <BT> ·
    10. X Z . <BK> <SK>
    Pro-Zeichen werden als + (<AR>), = (<BT>/<BK>, identischer Klang) und
    * (<SK>) getippt bzw. gegeben. Empfehlung der CW Academy: Hören 25 WPM
    bei Farnsworth 6, Geben 15 WPM.
  - Beide Methoden führen getrennte Lernstände; die Zeichernstatistik und der
    Übungsverlauf sind gemeinsam.
- **TIPPEN**: Gehörtes Zeichen hören und eintippen (Sofortprüfung oder Enter).
- **GEBEN**: Gehörtes Zeichen mit der Handtaste zurückgeben:
  - Strg links halten (Handtaste), oder
  - die große Bildschirmtaste mit Maus/Touch gedrückt halten.
  - Mithörton (Sidetone) mit einstellbarer Tonhöhe, tolerante Dekodierung optional.
- **Audio**: Sinuston, Tonhöhe 200–1200 Hz, Tempo (WPM) und effektive
  Geschwindigkeit (Farnsworth) getrennt einstellbar.
- **Statistiken**: Trefferquote je Zeichen (≥90 % grün, ≥70 % gelb, darunter rot),
  häufige Verwechslungen, Verlauf der letzten Übungen.
- **Eigene Zeichenfolge** statt Koch-Lektion übbar.
- **Lektionsschwelle**: Aufgaben je Übung und nötige Trefferquote einstellbar
  (Standard 25 Aufgaben, 90 %).

## Bauen und Starten

Einmalig Rust installieren (rustup): <https://rustup.rs>

```bash
cd morsetrainer
cargo run --release
```

Der erste Build lädt die Abhängigkeiten (eframe/egui für die GUI, cpal für Audio,
serde für den Lernstand) – danach läuft alles offline.

### Fertige Binärdatei

```bash
cargo build --release
```

Die ausführbare Datei liegt dann in `target/release/` (Windows:
`morsetrainer.exe`). Sie braucht nur die System-Audioausgabe, sonst nichts.

## Bedienung

1. Modus wählen: **TIPPEN** (eintippen) oder **GEBEN** (mit Taste geben).
2. Lektion wählen (freigeschaltete Lektionen stehen zur Auswahl) oder
   "Eigene Auswahl" mit einer Zeichenfolge aktivieren.
3. "Üben ▶" startet die Sitzung. Bei GEBEN: Strg links halten = Taste niederdrücken.
4. Nach der Sitzung: bei ausreichender Trefferquote wird die nächste Lektion
   freigeschaltet. Statistik und Lernstand erscheinen im rechten Bereich.

## Technischer Aufbau

| Datei | Aufgabe |
|---|---|
| `src/main.rs` | Einstieg, Fenster |
| `src/app.rs` | GUI, Sitzungsablauf, Eingaben |
| `src/morse.rs` | Zeichentabelle, Koch- und CWA-Folge, Audio-Synthese (PARIS-Standard, Farnsworth) |
| `src/audio.rs` | Audio-Ausgabe (cpal), Warteschlange, Mithörton |
| `src/keyer.rs` | Dekodierung der Handtaste über Punkt/Strich-Zeitmessung |
| `src/session.rs` | Sitzungszustände, Zufall |
| `src/progress.rs` | Einstellungen, Lernstand, JSON-Speicherung |

Lizenz: MIT
