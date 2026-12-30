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
      "Tap {phone.separateAll} and every instrument gets a volume of its own.",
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
      "Drag the bar of an instrument to change its volume.",
      "M mutes the instrument, so that you can play its part. S leaves only that one playing.",
      "Tap the picture of the instrument for more settings, such as the side it comes from.",
      "The click is right below the instruments. If it is off the beat, open {phone.click.settings} and hit {tempo.tap} along with the song.",
    ],
  },
  practice: {
    title: "Practice",
    line: "Slower, or in another key",
    steps: [
      "In {phone.speed.title}, the song plays slower or in another key. {phone.speed.reset} undoes it.",
      "In the {phone.bars.title}, hold the bar where the part begins and tap the last one. The part then repeats.",
      "Turn on {guide.chords} and {guide.lyrics} to follow along while you play. If the song has no lyrics, tap {phone.lyrics.lookUp}.",
    ],
  },
  record: {
    title: "Record",
    line: "You, playing along with the song",
    steps: [
      "Use headphones, best with a cable. With the speaker, the microphone records the song too.",
      "Do you have an audio interface? Connect it, tap {phone.input.title} and choose the channel: its bar moves when you play.",
      "Tap ● to record along with the song and {phone.record.stop} to finish.",
      "The recording is kept as you played it. Set its volume with its bar. With separated instruments, {mix.balanceShort} puts it in place of the original instrument.",
      "Does the recording sound late or early? Set it right in {phone.takes.timing}.",
    ],
  },
  video: {
    title: "Record with video",
    line: "A video that is ready to post",
    steps: [
      "Tap the camera to film yourself playing. The sound comes from the microphone or interface you chose in {phone.input.title}.",
      "Then, in {phone.video.make}, choose the format, put texts on the picture and cut the beginning and the end.",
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
      "Tap {phone.lists.new} and add the songs: a set, a rehearsal, what you practice.",
      "Drag a song by its three lines to change the order.",
      "{phone.lists.play} starts with the first song. With {playlist.auto} turned on, the playlist goes on by itself, even with the screen locked.",
    ],
  },
  export: {
    title: "Export",
    line: "Your mix, outside the app",
    steps: [
      "With the song open, tap {export.audio}: what you hear, with your recording, becomes a single file.",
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
      "Your interface does not record? Disconnect other USB microphones, such as a webcam’s, connect the interface again and check the {phone.input.title}.",
      "Separated instruments take space. This button, at the end of the song’s screen, deletes only the instruments: the song and the recordings stay.",
      {
        iphone: "If you delete the app, its songs and recordings go with it. Before that, copy the Joshua+ folder to another place in the Files app.",
        android: "If you uninstall the app, its songs and recordings go with it. Before that, export what you want to keep.",
      },
    ],
  },
};
