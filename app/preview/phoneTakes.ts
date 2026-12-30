// Recording and takes of the phone app, mocked. URL parameters:
//   &takes=1|4 opens a song with that many takes (none without it);
//   &mic=denied|phone|none refuses the microphone, offers a telephone-quality one or
//   finds none; &mic=usb connects an interface with four channels;
//   &mic=refused is a phone that stays with a webcam;
//   &film=1 gives take 4 a video; &camera=denied refuses the camera;
//   &count=1 keeps the count-in running; &ending=interrupted|saturated|waited|full ends a
//   recording that way; &left=1 shows recordings left by a closed app
import { emit } from "@tauri-apps/api/event";
import type { LeftRecordings, Listening, PhoneInput, SongProject, TakeEntry, TransportTick } from "../src/lib/types";

const DAY = 86_400;
const NOW = Date.UTC(2026, 11, 30, 19, 5) / 1000;

export function mockTakes(project: SongProject, params: URLSearchParams) {
  const entry = (n: number, name: string, daysAgo: number, offsetSecs: number, lengthSecs: number): TakeEntry => ({
    id: `take-${n}`, name, file: `takes/rec-${n}.wav`, offsetSecs, createdUnix: NOW - daysAgo * DAY,
    gainDb: 0, pan: 0, muted: false, solo: false, room: 0, tone: 0, body: 0,
    active: false, shiftMs: 0, lengthSecs, bytes: Math.round(lengthSecs * 288_000),
    filmBytes: params.get("film") === "1" && n === 4 ? Math.round(lengthSecs * 1_000_000) : null,
  });
  let takes = [
    entry(4, "Take 4", 0, 0, 214),
    entry(3, "Solo com a Telecaster nova, quase lá", 1, 104.2, 41),
    entry(2, "Take 2", 1.2, 0, 214),
    entry(1, "Take 1", 6, 0, 128),
  ].slice(4 - Number(params.get("takes") ?? 0));
  if (takes[0]) takes[0].active = true;
  let newShiftMs = 0;
  let left: LeftRecordings = { recovered: [], unsaved: [] };
  if (params.get("left") === "1") {
    left = {
      recovered: [{ id: "take-1", name: "Take 1", songId: project.id, title: project.title, saturatedDb: null, film: false }],
      unsaved: [{ id: "0123456789abcdef", songId: "wonderwall-2", title: "Wonderwall", createdUnix: NOW - DAY, lengthSecs: 97, bytes: 28_000_000 }],
    };
  }
  let recordingSince: number | null = null;
  let filming = false;
  const mic = params.get("mic");
  const connected = [
    ...(mic === "refused" ? [{ id: "cam", name: "HD Pro Webcam C920", channels: 2 }, { id: "usb", name: "Scarlett 2i2 USB", channels: 2 }] : []),
    ...(mic === "usb" ? [{ id: "usb", name: "AG06MK2", channels: 4 }] : []),
    { id: "phone", name: mic === "phone" ? "AirPods de Ana" : "Microfone do iPhone", channels: 1 },
  ];
  let input: PhoneInput = { ...connected[0]!, firstChannel: 0, stereo: mic === "usb" };
  let used = params.get("takes") !== null;
  let levels: ReturnType<typeof setInterval> | undefined;

  function listen(): Listening {
    if (mic === "denied") throw { code: "microphone_denied", message: "" };
    if (mic === "none") throw { code: "no_input", message: "" };
    used = true;
    clearInterval(levels);
    levels = setInterval(() => void emit("channel-levels", Array.from({ length: input.channels }, (_, i) => (i === 1 ? 0.3 + Math.random() * 0.2 : 0.004))), 50);
    const { channels, firstChannel, stereo } = input;
    return { inputs: connected.map(({ id, name }) => ({ id, name, active: id === input.id })), channels, firstChannel, stereo, lowQuality: mic === "phone", refused: mic === "refused" ? "Scarlett 2i2 USB" : null };
  }

  const view = () => {
    const heard = takes.filter((t) => t.active).map(({ active: _a, shiftMs: _s, lengthSecs: _l, bytes: _b, filmBytes: _f, ...take }) => take);
    project.takes = heard;
    return { project: structuredClone(project), peaks: [], audioReady: true, cover: null };
  };
  const activate = (id: string | undefined) => (takes = takes.map((t) => ({ ...t, active: t.id === id })));

  function finish(): void {
    recordingSince = null;
    const ending = params.get("ending");
    if (ending === "full") {
      left.unsaved = [{ id: "fedcba9876543210", songId: project.id, title: project.title, createdUnix: NOW, lengthSecs: 214, bytes: 62_000_000 }];
      void emit("take-finished", { ending: "stopped", take: null, error: { code: "io", message: "" }, overflowed: false, waited: false, filmLost: false, song: view() });
      return;
    }
    const n = takes.length + 1;
    takes = [{ ...entry(n, `Take ${n}`, 0, 0, 96), filmBytes: filming ? 96_000_000 : null }, ...takes];
    activate(`take-${n}`);
    const take = { id: `take-${n}`, name: `Take ${n}`, songId: project.id, title: project.title, saturatedDb: ending === "saturated" ? -9.5 : null, film: filming };
    void emit("take-finished", { ending: ending === "interrupted" ? ending : "stopped", take, error: null, overflowed: false, waited: ending === "waited", filmLost: false, song: view() });
  }

  /** Speed and key while practising. */
  let practice = { speed: 1, key: 0 };

  view();
  return {
    /** Answers a command, or returns `undefined` if it is not one of these. */
    answer(cmd: string, args: { id: string; name: string; ms: number; firstChannel: number; stereo: boolean; film: boolean; front: boolean; speed: number; key: number }): unknown {
      switch (cmd) {
        case "set_practice":
          practice = { speed: args.speed, key: args.key };
          return null;
        case "open_microphone":
          return listen();
        case "close_microphone":
          clearInterval(levels);
          return null;
        case "choose_input": {
          const chosen = connected.find((i) => i.id === args.id);
          if (chosen) input = { ...chosen, firstChannel: 0, stereo: chosen.channels > 1 };
          return listen();
        }
        case "choose_channels":
          input = { ...input, firstChannel: args.firstChannel, stereo: args.stereo };
          return listen();
        case "open_camera":
          if (params.get("camera") === "denied") throw { code: "camera_denied", message: "" };
          // Something bright and something dark where the picture would be.
          document.documentElement.style.backgroundImage = args.front ? "linear-gradient(160deg,#e8d9c0,#8a6f52 45%,#1d2733)" : "linear-gradient(200deg,#9fc3d9,#4d6b57 55%,#20180f)";
          return { front: args.front, canFlip: true };
        case "close_camera":
          document.documentElement.style.backgroundImage = "";
          return null;
        case "watch_export":
          return null;
        case "remove_take_film":
          takes = takes.map((t) => (t.id === args.id ? { ...t, filmBytes: null } : t));
          return { takes: structuredClone(takes), newShiftMs, input };
        case "export_take_video":
          return (async () => {
            for (let p = 0.02; p <= 1; p += 0.02) {
              void emit("export-progress", p);
              await new Promise((r) => setTimeout(r, params.get("slow") === "1" ? 1000 : 20));
            }
            return `/Users/musician/Music/Joshua+/Exports/${project.title} take-4.mp4`;
          })();
        case "start_take": {
          const microphone = listen();
          clearInterval(levels);
          recordingSince = performance.now();
          practice = { speed: 1, key: 0 };
          filming = args.film;
          return { fromSecs: 0, microphone };
        }
        case "stop_take":
          if (recordingSince !== null) setTimeout(finish, params.get("saving") === "1" ? 60_000 : 300);
          return null;
        case "list_takes":
          return { takes: structuredClone(takes), newShiftMs, input: used ? input : null };
        case "use_take":
          activate(args.id);
          return view();
        case "rename_take":
          takes = takes.map((t) => (t.id === args.id ? { ...t, name: args.name } : t));
          return null;
        case "shift_take":
          takes = takes.map((t) => (t.id === args.id ? { ...t, shiftMs: args.ms } : t));
          return view();
        case "remove_take":
          takes = takes.filter((t) => t.id !== args.id);
          return view();
        case "set_record_offset":
          newShiftMs = args.ms;
          return null;
        case "get_left_recordings": {
          const now = left;
          left = { recovered: [], unsaved: left.unsaved };
          return now;
        }
        case "save_left_recording":
          left.unsaved = [];
          return { id: "take-9", name: "Take 9", songId: "wonderwall-2", title: "Wonderwall", saturatedDb: null, film: false };
        case "discard_recording":
          left.unsaved = [];
          return null;
        default:
          return undefined;
      }
    },
    /** What differs from a song that plays, while recording. */
    transport(): Partial<TransportTick> {
      if (recordingSince === null) return { ...practice, ...(params.get("paused") === "1" ? { playing: false, positionSecs: 0 } : {}) };
      const countingIn = params.get("count") === "1";
      return { recording: true, countingIn, positionSecs: countingIn ? 0 : (performance.now() - recordingSince) / 1000 + 71 };
    },
  };
}
