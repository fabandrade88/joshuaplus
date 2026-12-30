// What the screen of an open song shows. It outlives the screen: the chart of
// the bars, the camera and others take its place for a while.
export const SONG_PARTS = ["mix", "practice", "takes"] as const;
export type SongScreenPart = (typeof SONG_PARTS)[number];

class SongScreen {
  part = $state<SongScreenPart>("mix");
  /** It is on the screen, and shows the app's messages where they cover nothing. */
  showing = $state(false);
  private last: string | undefined;

  /** A song is opened: another one than before begins with its instruments. */
  enter(song: string | undefined): void {
    if (song !== this.last) this.part = "mix";
  }

  /** The song is left. In a playlist it may be another than the first one. */
  leave(song: string | undefined): void {
    this.last = song;
  }
}

export const songScreen = new SongScreen();
