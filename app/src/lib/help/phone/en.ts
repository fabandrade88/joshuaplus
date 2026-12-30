import type { PhoneHelp } from "./types";

export const phoneHelpEn: PhoneHelp = {
  start: {
    title: "First steps",
    line: "From a song to its instruments",
    steps: [
      {
        iphone: "Tap {phone.import} and choose a song of yours in the Files app, from this device or iCloud Drive.",
        android: "Tap {phone.import} and choose a song of yours, from this device or Google Drive.",
      },
      "Tap the song to open it and ▶ to listen. Joshua+ finds the tempo and puts a click on its beat.",
      "An open song has three parts, at the top: {phone.mix.instruments}, {phone.practice.title} and {phone.record.title}. Below, ▶ plays and ● records, whichever part you are in.",
      "In {phone.mix.instruments}, tap {phone.separateAll} and every instrument gets a volume of its own.",
      "The first time, the app asks to download the separation engine. After that it works without internet. Keep Joshua+ open while it separates.",
      "Use files of yours, such as MP3, M4A, WAV or FLAC. Songs downloaded in streaming services are protected and do not open in other apps.",
    ],
  },
  folders: {
    title: "Music folders",
    line: "A whole folder, nothing copied",
    steps: [
      {
        iphone: "With {phone.catalog.add}, Joshua+ shows all songs of a folder of yours. They stay where they are.",
        android: "With {phone.catalog.add}, Joshua+ shows all songs of a folder of yours. They stay where they are. The Download folder itself cannot be chosen, but a folder inside it can.",
      },
      "A song is copied to the app only when you open or separate it, so the folder takes no space.",
      "New songs in the folder? Tap this arrow, next to the folder’s name, and they appear.",
    ],
  },
  mix: {
    title: "Volumes and click",
    line: "Play the part of an instrument",
    steps: [
      "In {phone.mix.instruments}, drag the slider of an instrument to change its volume.",
      "The speaker mutes the instrument, so that you can play its part. {phone.solo.only} leaves only that one playing.",
      "{phone.pan.title}, below the instruments, moves each one more to one side. {mix.reset} puts every volume back.",
      "The metronome is right below the instruments. Its gear opens the sound of the click and the count-in before the song.",
      "{phone.click.fix} Tap the gear, open that line and use {phone.click.tap} along with the song, 4 times or more: the click follows you.",
    ],
  },
  practice: {
    title: "Practise",
    line: "Slower, or in another key",
    steps: [
      "In {phone.practice.title}, drag the sliders for speed and key: the song plays slower or in another key. {phone.speed.reset} undoes it.",
      "To repeat a part, tap {phone.loop.title}. In {phone.bars.title}, tap where the part begins and then where it ends.",
      "Turn on {guide.chords} and they show above ▶ while the song plays. Turn on {guide.lyrics} and tap {guide.paste} to read along.",
      "Above ▶ you see what is on, in every part of the screen: another speed, a part that repeats, {phone.solo.only}. Tap it to turn it off.",
    ],
  },
  record: {
    title: "Record",
    line: "You, playing along with the song",
    steps: [
      "Use headphones, best with a cable. With the speaker, the microphone records the song too.",
      "Do you have an audio interface? Connect it, tap {phone.input.title} in {phone.record.title} and choose the channel: its bar moves when you play.",
      "Tap ● to record along with the song and {phone.record.stop} to finish. The new recording is then in {phone.record.title}.",
      "The recording is kept as you played it. Set its volume here, next to the {phone.mix.song}. To mute the instrument you play, use its speaker in {phone.mix.instruments}.",
      "Below is the list of the song’s recordings. Tap one to hear it: from then on, that one plays with the song.",
      "Does a recording sound late or early? Tap ⋯ next to it and move it in {phone.takes.timing}. You can also rename or delete it there.",
    ],
  },
  video: {
    title: "Record with video",
    line: "A video that is ready to post",
    steps: [
      "Tap the camera, next to ●, to film yourself playing. The sound comes from what you chose in {phone.record.title}, under {phone.input.title}.",
      "Then tap {phone.video.make} in {phone.record.title}: choose the format, add texts and cut the beginning and the end. Later, it is behind ⋯ next to the recording.",
      {
        iphone: "Tap {phone.export.share} to post it or save it in Photos. The video also stays in the Files app, in the Exports folder of Joshua+.",
        android: "Tap {phone.export.share} to post it, or choose “Save on this phone” there. Do it soon: the app deletes the video after a day.",
      },
    ],
  },
  lists: {
    title: "Playlists",
    line: "Your set, in the right order",
    steps: [
      "Tap {phone.lists.new} and add the songs: a set, a rehearsal, what you practise.",
      "Drag a song by its three lines to change the order.",
      "{phone.lists.play} starts with the first song. With {playlist.auto} turned on, the playlist goes on by itself, even with the screen locked.",
    ],
  },
  export: {
    title: "Share audio",
    line: "Your mix, outside the app",
    steps: [
      "In the open song, tap this arrow at the top and then {phone.export.title}: what you hear, with your recording, becomes a single file.",
      {
        iphone: "Share it right away or get it later in the Files app, in the Exports folder of Joshua+.",
        android: "Share it right away, or choose “Save on this phone” there: the app deletes the file after a day.",
      },
    ],
  },
  care: {
    title: "Tips and problems",
    line: "Permissions, interface, space",
    steps: [
      {
        iphone: "It does not record or film? Open the device’s Settings, choose Joshua+ in the list of apps and turn on the microphone and the camera.",
        android: "It does not record or film? In the device’s settings, open Apps, Joshua+ and Permissions, and allow the microphone and the camera.",
      },
      "Your interface does not record? Disconnect other USB microphones, such as a webcam’s, connect the interface again and choose it in {phone.record.title}, under {phone.input.title}.",
      "To rename a song, put it in a playlist or delete it, open it and tap ⋯ at the top.",
      "The library shows how many songs can be separated. This button, also behind ⋯, makes room for another: only the instruments go.",
      {
        iphone: "If you delete the app, its songs and recordings go with it. Before that, copy the Joshua+ folder to another place in the Files app.",
        android: "If you uninstall the app, its songs and recordings go with it. Before that, export what you want to keep.",
      },
    ],
  },
};
