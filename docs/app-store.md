# Texts for the App Store

What goes into App Store Connect, in the three languages of the app. Limits (Apple, read on 2026-12-30): name and subtitle 30 characters, promotional text 170, description 4,000, keywords 100 **bytes** (an accented letter counts as two). A name has to be free in the whole store: if "Joshua+" is taken, use the second one. The name under the icon stays "Joshua+".

The pictures (1320 × 2868) come from the preview with `?phone=1&store=1`, which uses invented songs only: `app/preview/store.ts`.

- Category: Music. Second category: Photo & Video
- Support address: https://github.com/fabandrade88/joshuaplus/issues
- Privacy policy: https://github.com/fabandrade88/joshuaplus/blob/main/PRIVACY.md

## Answers in App Store Connect

- **App privacy:** see the table in `PRIVACY.md`. Looking up lyrics sends the song's title, artist, album and length to LRCLIB, when the user taps for it. Declare "Search history / other user content" only if LRCLIB keeps it: ask when registering there. Without the lookup the answer is "Data not collected".
- **Encryption:** only what is in iOS (`ITSAppUsesNonExemptEncryption` is `false`; the app has no encryption of its own). No papers, France included.
- **Age rating:** nothing from the list. No web browser, no chat, no content of other users.
- **Content rights:** the app has no content of others; lyrics come from LRCLIB if the user asks.
- **Digital Services Act:** say whether you are a trader. A trader's address, phone number and e-mail appear in the store in the EU.
- **Version:** 1.0.0 for the first one in the store.

## Notes for App Review

> Joshua+ splits a song into instruments on the device, so that a musician can mute one and play it.
>
> How to try it: (1) Tap "Import songs" and choose the song attached to these notes, after saving it in the Files app. (2) Open it and tap "Separate instruments". The app asks before it downloads the separation engine, one file of 136 MB with the weights of a neural network. It is data, not code, and is checked before it is used. (3) Keep the app open for two or three minutes. (4) Mute an instrument with M and press play. (5) The red dot records you with the song, the camera button films you. Use headphones.
>
> There is no account, no purchase and no advertising. Songs, recordings and videos stay on the device.
>
> Limits, the same for everybody: 10 separated songs at a time and one playlist. "Free up" at the end of a song's screen makes room for another song. Nothing in the app is locked or sold.
>
> Background audio: the song goes on with the screen locked and is controlled from the lock screen. Nothing runs in the background when no song plays and nothing is being recorded.
>
> The app opens only files the user has. It downloads no music, and files protected by streaming services do not open.
>
> Lyrics: only when the user taps "Look up lyrics", from LRCLIB (lrclib.net). Its authorization is attached.

Attach: an own song of about a minute, LRCLIB's authorization, and a short film of the app recording with a USB interface, which App Review may not have.

## English

- name: Joshua+
- name if taken: Joshua+: Split & Play Along
- subtitle: Split songs and play along
- promotional: Split a song of yours into instruments, mute the one you play and take its place. Record yourself, film it and share the video. All on your iPhone.
- keywords: stems,vocal,remover,karaoke,backing,track,drums,bass,guitar,practice,metronome,recorder,chords

### Description

Joshua+ splits your songs into instruments, so that you can take the place of one of them.

SPLIT YOUR SONGS
• Vocals, drums, bass, guitar, keys and everything else, each with its own volume
• It happens on your iPhone. Your songs are not sent anywhere
• Keep up to 10 separated songs. Free the instruments of one to separate another

PLAY ALONG
• Mute the instrument you play, or hear only that one
• A click that follows the beat of the song, with a count-in
• Slower or faster, in another key, or one part again and again
• Chords as the song plays, and lyrics you can look up or type in
• A bar map with the parts of the song

RECORD YOURSELF
• With the microphone of the iPhone or with a USB audio interface
• As many takes as you like, each saved exactly as you played it

MAKE A VIDEO
• Film yourself while you play, with the good sound of your recording
• Widescreen, upright, square or feed, with title, artist, cover and your own text

BRING YOUR SONGS
• From the Files app or from a whole folder of yours
• A playlist for your band, your lessons or your next concert
• Goes on playing with the screen locked

PRIVATE
No account, no ads, no tracking. The internet is only used to download the separation engine once, and to look up lyrics when you ask for it.

Use audio files that are yours to use. Songs from streaming services are protected and cannot be opened. Splitting takes a few minutes per song, with the app open. New features come with updates.

## Português (Brasil)

- name: Joshua+
- name if taken: Joshua+: Separe e Toque
- subtitle: Separe a música e toque junto
- promotional: Separe uma música sua em instrumentos, silencie o que você toca e assuma o lugar dele. Grave, filme e compartilhe o vídeo. Tudo no seu iPhone.
- keywords: separar,voz,karaoke,playback,bateria,baixo,guitarra,violão,metronomo,gravador,cifra,ensaio,stems

### Description

O Joshua+ separa as suas músicas em instrumentos, para você tocar no lugar de um deles.

SEPARE SUAS MÚSICAS
• Voz, bateria, baixo, guitarra, teclas e o resto, cada um com o seu volume
• Tudo acontece no seu iPhone. Suas músicas não são enviadas para lugar nenhum
• Guarde até 10 músicas separadas. Libere os instrumentos de uma para separar outra

TOQUE JUNTO
• Silencie o instrumento que você toca, ou ouça só ele
• Um clique que segue a batida da música, com contagem no começo
• Mais devagar ou mais rápido, em outro tom, ou repetindo um trecho
• Acordes enquanto a música toca, e letra para buscar ou escrever
• Mapa de compassos com as partes da música

GRAVE-SE
• Com o microfone do iPhone ou com uma interface de áudio USB
• Quantas gravações quiser, cada uma salva exatamente como você tocou

FAÇA UM VÍDEO
• Filme-se tocando, com o som bom da sua gravação
• Deitado, em pé, quadrado ou para o feed, com título, artista, capa e o seu texto

TRAGA SUAS MÚSICAS
• Do app Arquivos ou de uma pasta inteira sua
• Uma lista para a banda, as aulas ou o próximo show
• Continua tocando com a tela bloqueada

PRIVADO
Sem conta, sem anúncios, sem rastreamento. A internet só é usada para baixar o motor de separação uma vez e para buscar uma letra quando você pede.

Use arquivos de áudio que você tem o direito de usar. Músicas de serviços de streaming são protegidas e não abrem. Separar leva alguns minutos por música, com o app aberto. Novas funções chegam com as atualizações.

## Deutsch

- name: Joshua+
- name if taken: Joshua+: Trennen & Mitspielen
- subtitle: Songs trennen und mitspielen
- promotional: Zerlege deine Songs in Instrumente, schalte deins stumm und spiel es selbst. Nimm dich auf, film dich und teile das Video. Alles auf deinem iPhone.
- keywords: stems,karaoke,gesang,entfernen,playback,schlagzeug,bass,gitarre,metronom,akkorde,aufnahme,proben

### Description

Joshua+ zerlegt deine Songs in Instrumente, damit du eines davon selbst spielen kannst.

SONGS TRENNEN
• Gesang, Schlagzeug, Bass, Gitarre, Tasten und der Rest, jeweils mit eigener Lautstärke
• Alles passiert auf deinem iPhone. Deine Songs werden nirgendwohin gesendet
• Behalte bis zu 10 getrennte Songs. Gib die Instrumente eines Songs frei, um einen weiteren zu trennen

MITSPIELEN
• Schalte dein Instrument stumm oder höre nur dieses
• Ein Klick, der dem Takt des Songs folgt, mit Einzähler
• Langsamer oder schneller, in einer anderen Tonart oder eine Stelle immer wieder
• Akkorde, während der Song läuft, und Songtexte zum Suchen oder Eintippen
• Eine Taktübersicht mit den Teilen des Songs

AUFNEHMEN
• Mit dem Mikrofon des iPhones oder einem USB-Audiointerface
• So viele Aufnahmen, wie du willst, jede genau so gespeichert, wie du gespielt hast

VIDEO ERSTELLEN
• Film dich beim Spielen, mit dem guten Ton deiner Aufnahme
• Quer, hochkant, quadratisch oder für den Feed, mit Titel, Künstler, Cover und eigenem Text

DEINE SONGS
• Aus der App „Dateien“ oder aus einem ganzen Ordner von dir
• Eine Liste für die Band, den Unterricht oder das nächste Konzert
• Spielt bei gesperrtem Bildschirm weiter

PRIVAT
Kein Konto, keine Werbung, kein Tracking. Das Internet wird nur gebraucht, um einmal das Trennmodul zu laden und um einen Songtext zu suchen, wenn du es möchtest.

Verwende Audiodateien, die du nutzen darfst. Songs aus Streamingdiensten sind geschützt und lassen sich nicht öffnen. Das Trennen dauert einige Minuten pro Song, bei geöffneter App. Neue Funktionen kommen mit Updates.
