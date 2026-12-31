// The small file of "Export audio" on a computer: the mix as AAC in an M4A
// file, encoded by the web view like the sound of the videos. The phones
// encode it themselves (`native::encode_sound`).
import {
  Conversion,
  CustomSource,
  Input,
  Mp4OutputFormat,
  Output,
  Quality,
  StreamTarget,
  WAVE,
  canEncodeAudio,
  type StreamTargetChunk,
} from "mediabunny";
import { api } from "./api";

/** In bit/s, the best first. Windows' encoder ends at the last one. */
const BITRATES = [320_000, 256_000, 192_000];
/** The rates the mix comes in (`sound_rate` in the backend). */
const RATES = [44_100, 48_000];
/** Bytes per read from and write to the backend. */
const PIECE = 4 * 1024 * 1024;
/** Part of the work that was done when the sound is there (`SOUND_SHARE`). */
const SOUND_SHARE = 0.5;

const constant = (bitrate: number) => new Quality({ bitrate, bitrateMode: "constant" });

let best: Promise<number | null> | null = null;
/** The best bit rate this system's encoder takes; `null` if it has none. */
export function m4aBitrate(): Promise<number | null> {
  best ??= (async () => {
    if (typeof AudioEncoder === "undefined") return null;
    for (const bitrate of BITRATES) {
      const able = RATES.map((sampleRate) => canEncodeAudio("aac", { numberOfChannels: 2, sampleRate, quality: constant(bitrate) }));
      if ((await Promise.all(able)).every(Boolean)) return bitrate;
    }
    return null;
  })().catch(() => null);
  return best;
}

/** Exports the mix of the open song. Returns the path of the file; after an
 *  error there is none. `onProgress` goes on from where the backend's
 *  `export-progress` ends. */
export async function exportM4a(includeClick: boolean, onProgress: (done: number) => void): Promise<string> {
  const bitrate = await m4aBitrate();
  if (bitrate === null) throw new Error("no AAC encoder");
  const { handle, size } = await api.mixSoundBegin(includeClick);
  let finished = false;
  try {
    const input = new Input({
      formats: [WAVE],
      source: new CustomSource({
        getSize: () => size,
        read: async (start, end) => new Uint8Array(await api.mixSoundRead(handle, start, end - start)),
        prefetchProfile: "network",
      }),
    });
    const writable = new WritableStream<StreamTargetChunk>({
      write: (piece) => api.videoSaveChunk(handle, piece.data, piece.position),
    });
    const output = new Output({
      // The index comes first, so that the file plays while it still loads.
      format: new Mp4OutputFormat({ fastStart: "in-memory" }),
      target: new StreamTarget(writable, { chunked: true, chunkSize: PIECE }),
    });
    try {
      const audio = { codec: "aac", quality: constant(bitrate) } as const;
      const conversion = await Conversion.init({ input, output, audio, showWarnings: false });
      let told = 0;
      conversion.onProgress = (done) => {
        if (done < told + 0.01 && done < 1) return;
        told = done;
        onProgress(SOUND_SHARE + done * (1 - SOUND_SHARE));
      };
      await conversion.execute();
    } finally {
      input.dispose();
    }
    finished = true;
  } finally {
    if (!finished) await api.videoSaveEnd(handle, false).catch(() => undefined);
  }
  const path = await api.videoSaveEnd(handle, true);
  if (!path) throw new Error("an empty file");
  return path;
}
