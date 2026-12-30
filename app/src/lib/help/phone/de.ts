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
      "Tippe auf {phone.separateAll}, und jedes Instrument bekommt seine eigene Lautstärke.",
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
      "Zieh am Balken eines Instruments, um seine Lautstärke zu ändern.",
      "M schaltet das Instrument stumm, damit du es selbst spielst. S lässt nur dieses eine klingen.",
      "Tippe auf das Bild des Instruments für weitere Einstellungen, etwa die Seite, von der es klingt.",
      "Der Klick steht direkt unter den Instrumenten. Liegt er neben dem Takt, öffne {phone.click.settings} und tippe {tempo.tap} im Takt des Songs.",
    ],
  },
  practice: {
    title: "Üben",
    line: "Langsamer, in anderer Tonart",
    steps: [
      "Unter {phone.speed.title} läuft der Song langsamer oder in einer anderen Tonart. {phone.speed.reset} macht es rückgängig.",
      "Halte in der {phone.bars.title} den Takt gedrückt, mit dem die Stelle beginnt, und tippe auf den letzten. Die Stelle wiederholt sich dann.",
      "Schalte {guide.chords} und {guide.lyrics} ein, um beim Spielen mitzulesen. Fehlt der Text, tippe auf {phone.lyrics.lookUp}.",
    ],
  },
  record: {
    title: "Aufnehmen",
    line: "Du, zusammen mit dem Song",
    steps: [
      "Nimm Kopfhörer, am besten mit Kabel. Über den Lautsprecher nimmt das Mikrofon auch den Song auf.",
      "Hast du ein Audio-Interface? Schließ es an, tippe auf {phone.input.title} und wähle den Kanal: Sein Balken bewegt sich, wenn du spielst.",
      "Tippe auf ●, um zum Song aufzunehmen, und auf {phone.record.stop}, um zu beenden.",
      "Die Aufnahme bleibt, wie du gespielt hast. Ihre Lautstärke stellst du am Balken ein. Bei getrennten Instrumenten setzt {mix.balanceShort} sie an die Stelle des Originals.",
      "Klingt die Aufnahme zu spät oder zu früh? Stell es unter {phone.takes.timing} richtig.",
    ],
  },
  video: {
    title: "Mit Video aufnehmen",
    line: "Ein Video, fertig zum Posten",
    steps: [
      "Tippe auf die Kamera, um dich beim Spielen zu filmen. Der Ton kommt vom Mikrofon oder Interface, das du unter {phone.input.title} gewählt hast.",
      "Wähle danach unter {phone.video.make} das Format, setz Texte auf das Bild und schneide Anfang und Ende.",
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
    title: "Exportieren",
    line: "Dein Mix außerhalb der App",
    steps: [
      "Tippe im geöffneten Song auf {export.audio}: Was du hörst, mit deiner Aufnahme, wird eine einzige Datei.",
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
      "Dein Interface nimmt nicht auf? Zieh andere USB-Mikrofone ab, etwa das einer Webcam, schließ das Interface neu an und prüfe den {phone.input.title}.",
      "Die Bibliothek zeigt, wie viele Songs getrennt sein können. Dieser Knopf am Ende der Songansicht schafft Platz: Nur die Instrumente werden gelöscht.",
      {
        iphone: "Löschst du die App, gehen Songs und Aufnahmen mit. Kopiere vorher in der App Dateien den Ordner von Joshua+ an einen anderen Ort.",
        android: "Deinstallierst du die App, gehen Songs und Aufnahmen mit. Exportiere vorher, was du behalten willst.",
      },
    ],
  },
};
