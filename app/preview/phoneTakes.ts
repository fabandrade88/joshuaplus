// Recording and takes of the phone app, mocked. URL parameters:
//   &takes=1|4 opens a song with that many takes (none without it);
//   &mic=denied|phone|none refuses the microphone, offers a telephone-quality one or
//   finds none; &mic=usb connects an interface with four channels;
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
      recovered: [{ id: "take-1", name: "Take 1", songId: project.id, title: project.title, saturatedDb: null }],
      unsaved: [{ id: "0123456789abcdef", songId: "wonderwall-2", title: "Wonderwall", createdUnix: NOW - DAY, lengthSecs: 97, bytes: 28_000_000 }],
    };
  }
  let recordingSince: number | null = null;
  const mic = params.get("mic");
  const connected = [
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
    return { inputs: connected.map(({ id, name }) => ({ id, name, active: id === input.id })), channels, firstChannel, stereo, lowQuality: mic === "phone" };
  }

  const view = () => {
    const heard = takes.filter((t) => t.active).map(({ active: _a, shiftMs: _s, lengthSecs: _l, bytes: _b, ...take }) => take);
    project.takes = heard;
    return { project: structuredClone(project), peaks: [], audioReady: true, cover: null };
  };
  const activate = (id: string | undefined) => (takes = takes.map((t) => ({ ...t, active: t.id === id })));

  function finish(): void {
    recordingSince = null;
    const ending = params.get("ending");
    if (ending === "full") {
      left.unsaved = [{ id: "fedcba9876543210", songId: project.id, title: project.title, createdUnix: NOW, lengthSecs: 214, bytes: 62_000_000 }];
      void emit("take-finished", { ending: "stopped", take: null, error: { code: "io", message: "" }, overflowed: false, waited: false, song: view() });
      return;
    }
    const n = takes.length + 1;
    takes = [entry(n, `Take ${n}`, 0, 0, 96), ...takes];
    activate(`take-${n}`);
    const take = { id: `take-${n}`, name: `Take ${n}`, songId: project.id, title: project.title, saturatedDb: ending === "saturated" ? -9.5 : null };
    void emit("take-finished", { ending: ending === "interrupted" ? ending : "stopped", take, error: null, overflowed: false, waited: ending === "waited", song: view() });
  }

  view();
  return {
    /** Answers a command, or returns `undefined` if it is not one of these. */
    answer(cmd: string, args: { id: string; name: string; ms: number; firstChannel: number; stereo: boolean }): unknown {
      switch (cmd) {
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
        case "start_take": {
          const microphone = listen();
          clearInterval(levels);
          recordingSince = performance.now();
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
          return { id: "take-9", name: "Take 9", songId: "wonderwall-2", title: "Wonderwall", saturatedDb: null };
        case "discard_recording":
          left.unsaved = [];
          return null;
        default:
          return undefined;
      }
    },
    /** What differs from a song that plays, while recording. */
    transport(): Partial<TransportTick> {
      if (recordingSince === null) return params.get("paused") === "1" ? { playing: false, positionSecs: 0 } : {};
      const countingIn = params.get("count") === "1";
      return { recording: true, countingIn, positionSecs: countingIn ? 0 : (performance.now() - recordingSince) / 1000 + 71 };
    },
  };
}
