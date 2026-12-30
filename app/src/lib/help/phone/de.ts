import type { PhoneHelp } from "./types";

export const phoneHelpDe: PhoneHelp = {
  start: {
    title: "Erste Schritte",
    line: "Vom Song zu den Instrumenten",
    steps: [
      {
        iphone: "Tippe auf {phone.import} und wähle in der App Dateien einen eigenen Song, von diesem Gerät oder aus iCloud Drive.",
        android: "Tippe auf {phone.import} und wähle einen eigenen Song, von diesem Gerät oder aus Google Drive.",
      },
      "Tippe auf den Song, um ihn zu öffnen, und auf ▶, um ihn zu hören. Joshua+ findet das Tempo und legt einen Klick auf den Takt.",
      "Ein offener Song hat oben drei Bereiche: {phone.mix.instruments}, {phone.practice.title} und {phone.record.title}. Unten spielt ▶ ihn ab und ● nimmt auf, egal in welchem Bereich.",
      "Tippe unter {phone.mix.instruments} auf {phone.separateAll}, und jedes Instrument bekommt seine eigene Lautstärke.",
      "Beim ersten Mal bittet die App dich, die Trennung herunterzuladen. Danach geht es ohne Internet. Lass Joshua+ offen, während es trennt.",
      "Nimm eigene Dateien, etwa MP3, M4A, WAV oder FLAC. Songs aus Streamingdiensten sind geschützt und öffnen sich nicht in anderen Apps.",
    ],
  },
  folders: {
    title: "Musikordner",
    line: "Ganze Ordner, ohne zu kopieren",
    steps: [
      {
        iphone: "Mit {phone.catalog.add} zeigt Joshua+ alle Songs eines Ordners von dir. Sie bleiben, wo sie sind.",
        android: "Mit {phone.catalog.add} zeigt Joshua+ alle Songs eines Ordners von dir. Sie bleiben, wo sie sind. Der Ordner Download selbst lässt sich nicht wählen, ein Ordner darin schon.",
      },
      "Ein Song wird erst in die App kopiert, wenn du ihn öffnest oder trennst. So braucht der Ordner keinen Platz.",
      "Neue Songs im Ordner? Tippe auf diesen Pfeil neben dem Namen des Ordners, dann erscheinen sie.",
    ],
  },
  mix: {
    title: "Lautstärken und Klick",
    line: "Spiel ein Instrument selbst",
    steps: [
      "Zieh unter {phone.mix.instruments} am Regler eines Instruments, um seine Lautstärke zu ändern.",
      "Der Lautsprecher schaltet das Instrument stumm, damit du es selbst spielst. {phone.solo.only} lässt nur dieses eine klingen.",
      "{phone.pan.title}, unter den Instrumenten, rückt jedes mehr auf eine Seite. {mix.reset} stellt alle Lautstärken zurück.",
      "Das Metronom steht direkt unter den Instrumenten. Sein Zahnrad öffnet den Klang des Klicks und den Einzähler vor dem Song.",
      "{phone.click.fix} Tippe auf das Zahnrad, öffne diese Zeile und tippe mindestens 4-mal auf {phone.click.tap}, im Takt des Songs: Der Klick folgt dir.",
    ],
  },
  practice: {
    title: "Üben",
    line: "Langsamer, in anderer Tonart",
    steps: [
      "Zieh unter {phone.practice.title} an den Reglern für Tempo und Tonart: Der Song läuft langsamer oder in anderer Tonart. {phone.speed.reset} macht es rückgängig.",
      "Um eine Stelle zu wiederholen, tippe auf {phone.loop.title}. Tippe in der {phone.bars.title} auf ihren Anfang und dann auf ihr Ende.",
      "Schalte {guide.chords} ein, dann stehen sie über ▶, während der Song läuft. Schalte {guide.lyrics} ein und tippe auf {guide.paste}, um mitzulesen.",
      "Was an ist, steht in jedem Bereich über ▶: ein anderes Tempo, eine Stelle, die sich wiederholt, {phone.solo.only}. Tippe darauf, um es auszuschalten.",
    ],
  },
  record: {
    title: "Aufnehmen",
    line: "Du, zusammen mit dem Song",
    steps: [
      "Nimm Kopfhörer, am besten mit Kabel. Über den Lautsprecher nimmt das Mikrofon auch den Song auf.",
      "Hast du ein Audio-Interface? Schließ es an, tippe unter {phone.record.title} auf {phone.input.title} und wähle den Kanal: Sein Balken bewegt sich, wenn du spielst.",
      "Tippe auf ●, um zum Song aufzunehmen, und auf {phone.record.stop}, um zu beenden. Die neue Aufnahme steht dann unter {phone.record.title}.",
      "Die Aufnahme bleibt, wie du gespielt hast. Stell hier ihre Lautstärke neben {phone.mix.song} ein. Dein Instrument schaltest du unter {phone.mix.instruments} am Lautsprecher stumm.",
      "Darunter steht die Liste der Aufnahmen des Songs. Tippe auf eine, um sie zu hören: Ab dann läuft diese mit dem Song.",
      "Klingt eine Aufnahme zu spät oder zu früh? Tippe daneben auf ⋯ und verschieb sie unter {phone.takes.timing}. Dort kannst du sie auch umbenennen oder löschen.",
    ],
  },
  video: {
    title: "Mit Video aufnehmen",
    line: "Ein Video, fertig zum Posten",
    steps: [
      "Tippe auf die Kamera neben ●, um dich beim Spielen zu filmen. Was den Ton aufnimmt, wählst du unter {phone.record.title} bei {phone.input.title}.",
      "Tippe dann unter {phone.record.title} auf {phone.video.make}: Wähle Format und Texte, schneide Anfang und Ende. Später steht es hinter ⋯ neben der Aufnahme.",
      {
        iphone: "Tippe auf {phone.export.share}, um es zu posten oder in Fotos zu sichern. Das Video bleibt auch in der App Dateien, im Ordner Exports von Joshua+.",
        android: "Tippe auf {phone.export.share}, um es zu posten, oder wähle dort „Auf diesem Gerät speichern“. Mach es bald: Die App löscht das Video nach einem Tag.",
      },
    ],
  },
  lists: {
    title: "Listen",
    line: "Dein Programm, gut geordnet",
    steps: [
      "Tippe auf {phone.lists.new} und füge Songs hinzu: ein Programm, eine Probe, was du gerade übst.",
      "Zieh einen Song an den drei Linien, um die Reihenfolge zu ändern.",
      "{phone.lists.play} beginnt mit dem ersten Song. Ist {playlist.auto} an, läuft die Liste von selbst weiter, auch bei gesperrtem Bildschirm.",
    ],
  },
  export: {
    title: "Audio teilen",
    line: "Dein Mix außerhalb der App",
    steps: [
      "Tippe im offenen Song oben auf diesen Pfeil und dann auf {phone.export.title}: Was du hörst, mit deiner Aufnahme, wird eine einzige Datei.",
      {
        iphone: "Teile sie gleich oder hol sie später in der App Dateien aus dem Ordner Exports von Joshua+.",
        android: "Teile sie gleich, oder wähle dort „Auf diesem Gerät speichern“: Die App löscht die Datei nach einem Tag.",
      },
    ],
  },
  care: {
    title: "Tipps und Probleme",
    line: "Berechtigungen, Interface, Speicher",
    steps: [
      {
        iphone: "Aufnehmen oder Filmen geht nicht? Öffne die Einstellungen des Geräts, wähle Joshua+ in der Liste der Apps und schalte Mikrofon und Kamera ein.",
        android: "Aufnehmen oder Filmen geht nicht? Öffne in den Einstellungen des Geräts Apps, Joshua+ und Berechtigungen, und erlaube Mikrofon und Kamera.",
      },
      "Dein Interface nimmt nicht auf? Zieh andere USB-Mikrofone ab, etwa das einer Webcam, schließ das Interface neu an und wähle es unter {phone.record.title} bei {phone.input.title}.",
      "Um einen Song umzubenennen, in eine Liste zu setzen oder zu löschen, öffne ihn und tippe oben auf ⋯.",
      "Die Bibliothek zeigt, wie viele Songs getrennt sein können. Dieser Knopf, auch hinter ⋯, schafft Platz: Nur die Instrumente werden gelöscht.",
      {
        iphone: "Löschst du die App, gehen Songs und Aufnahmen mit. Kopiere vorher in der App Dateien den Ordner von Joshua+ an einen anderen Ort.",
        android: "Deinstallierst du die App, gehen Songs und Aufnahmen mit. Exportiere vorher, was du behalten willst.",
      },
    ],
  },
};
