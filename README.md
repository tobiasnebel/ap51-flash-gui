# ap51-flash GUI

Kleiner Rust-Wrapper für [ap51-flash](https://github.com/ap51-flash/ap51-flash), mit egui/eframe für Windows und Linux. Eine Crate, plattformspezifische Implementierungen in separaten Moduldateien.

## Bedienung

1. Das passende ap51-flash-Binary neben die GUI legen: `ap51-flash.exe` unter Windows, `ap51-flash` unter Linux. Alternativ wird ein einzelnes versioniertes Upstream-Binary mit Präfix `ap51-flash-` erkannt. Prüfsummen- und Signaturdateien werden nicht als Binary verwendet.
2. Unter Windows Npcap installieren und die GUI **als Administrator** starten. Unter Linux die GUI mit **Root-Rechten** starten, das CLI muss ausführbar sein (`chmod +x ap51-flash`).
3. Adapter auswählen, Ziel-MAC als `AA:BB:CC:DD:EE:FF` eingeben und Image auswählen.
4. **Start** anklicken, danach das Zielgerät einschalten bzw. in den gerätespezifischen Recovery-Modus versetzen.
5. Den Fortschritt und das Flash-Ergebnis selbst in der CLI-Ausgabe prüfen.
6. **Stop** beendet nach Rückfrage den CLI-Prozess. **Nächstes Gerät** leert anschließend die MAC-Eingabe und setzt den Fokus darauf; Adapter und Image bleiben ausgewählt.

Die GUI analysiert **keine Flash-Logmeldungen**. „CLI läuft“, „CLI gestoppt“ und der Exitcode beschreiben ausschließlich den lokalen Prozess. Sie bestätigen keinen erfolgreichen Flash. ap51-flash läuft normalerweise nach dem Flash weiter. Die Image-Endung allein bestätigt weder das richtige Format noch die Eignung für das Gerät.

Stop beendet unter Linux zunächst mit SIGTERM; nach zwei Sekunden folgt nötigenfalls ein erzwungenes Beenden. Unter Windows wird der Prozess direkt beendet (TerminateProcess). Das Stoppen des lokalen Prozesses steuert keinen bereits begonnenen Schreibvorgang im Router. Während Übertragung und Flashen weder unüberlegt abbrechen noch die Stromversorgung trennen. Das Fenster fragt vor dem Schließen eines laufenden Prozesses ebenfalls nach und wartet auf dessen Ende.

## Voraussetzungen und Ausgabe

- Berechtigungen werden vor dem Öffnen des Hauptfensters geprüft; bei fehlenden Rechten folgt eine Meldung und der Programmstart wird abgebrochen. Es erfolgt keine automatische Rechteerhöhung.
- Die erste Linux-Version akzeptiert Root oder beide effektiven Prozess-Capabilities `CAP_NET_RAW` und `CAP_NET_ADMIN`. Nur am CLI gesetzte Datei-Capabilities werden von der Startprüfung noch nicht berücksichtigt. Die Capabilities müssen auch beim Start des CLI wirksam bleiben; Root ist der empfohlene Weg für diese Version.
- CLI-Pfad, Ausführbarkeit und ladbare CLI-Abhängigkeiten werden durch `-v` und `-h` geprüft. Die funktionierende Adapterauflistung dient zugleich als Pcap-Laufzeitprüfung unter Windows. Ein erfolgreicher Test garantiert noch keinen exklusiven Zugriff auf den ausgewählten Adapter; Zugriffsfehler beim Start stehen in der Ausgabe. Es werden keine Treiber installiert und keine Netzwerkeinstellungen geändert.
- Auf Linux nutzt das native CLI Raw Sockets und benötigt keinen zusätzlichen Pcap-Treiber. Die GUI benötigt eine grafische Sitzung mit OpenGL sowie für Dateidialoge ein XDG-Desktop-Portal mit passendem Backend oder Zenity. Beim Root-Start müssen die Anzeige und die Dialogdienste für den gestarteten Prozess erreichbar sein; das hängt von Desktop und Startmethode ab. Den Root-Zugriff möglichst über die vom Desktop unterstützte Methode starten.
- Die Adapterliste wird aus der Hilfe auf stderr gelesen. Der Name bzw. die GUID wird übergeben, um wechselnde Adapternummern zu vermeiden; unmittelbar vor Start wird die Verfügbarkeit erneut geprüft. WLAN-/virtuelle Adapter können ebenfalls auftauchen, falls das CLI sie auflistet: den kabelgebundenen Ethernet-Adapter auswählen.
- stdout und stderr werden im Hintergrund gelesen, ohne Flash-Statusauswertung, einschließlich Ausgabe ohne abschließenden Zeilenumbruch. Die Reihenfolge zwischen beiden getrennten Streams ist nicht garantiert. Die Anzeige ist Text, kein Terminalemulator; ungültiges UTF-8 wird durch Ersatzzeichen dargestellt.
- Die Anzeige hält die letzten 2 MiB Ausgabe vor. Bei Überschreitung erscheint ein Hinweis. Kopieren und Speichern exportieren diesen Puffer. Ein neuer Start leert die bisherige Ausgabe.
- Der letzte Adapter und der letzte Image-Ordner werden über eframes lokalen Konfigurationsspeicher gemerkt; die Ziel-MAC wird nicht gespeichert.
- Die Geräte-/Image-Kompatibilität prüft weiterhin ap51-flash. Dateipfade werden ohne Shell als einzelne Prozessargumente übergeben.

## Entwickeln und Bauen

Rust 1.95 oder neuer und ein funktionierender Linker werden benötigt.

```text
cargo run
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
cargo build --locked --release
```

Bei `cargo run` muss das CLI neben dem Entwicklungsbinary in `target/debug/` liegen. Für die portable Auslieferung die GUI aus `target/release/` und das passende CLI zusammen in ein Verzeichnis kopieren. ap51-flash und Npcap werden nicht mitgeliefert oder automatisch heruntergeladen. Eventuelle Laufzeit-DLLs hängen von der verwendeten Windows-Toolchain ab; der CI-Build verwendet MSVC.

Für Linux-Builds unter Debian/Ubuntu sind unter anderem `build-essential`, `pkg-config`, `libxkbcommon-dev`, `libwayland-dev` und `libgl1-mesa-dev` sinnvoll. Die CI baut und testet jeweils nativ auf Windows und Linux; ein grafischer Hardwaretest ist zusätzlich erforderlich.

Die Prozess-Tests kompilieren `tests/fixtures/ap51-flash.rs` mit `rustc` zu einem temporären Fake-CLI. Sie benötigen weder Administratorrechte noch Npcap oder einen Router. Das Fake-CLI listet einen Adapter, schreibt auf stdout/stderr und läuft bis zum Stop weiter.

## Aufbau

```text
src/main.rs                    Programmeinstieg und Rechteprüfung
src/app.rs                     Oberfläche und Benutzereingaben
src/backend.rs                 CLI-Prüfung, Hintergrundprozess und Ausgabepuffer
src/adapters.rs                Einlesen der Adapterliste aus der CLI-Hilfe
src/validation.rs              MAC- und Dateiprüfung
src/platform/mod.rs            Auswahl der Plattformimplementierung
src/platform/platform-win.rs   Windows-Rechte und Prozessaufruf/-stop
src/platform/platform-linux.rs Linux-Rechte und Prozessaufruf/-stop
```

GUI, CLI und Treiber sind separate Komponenten. Bei einer gemeinsamen Weitergabe insbesondere die Lizenz- und Verteilungshinweise von ap51-flash und Npcap beachten.
