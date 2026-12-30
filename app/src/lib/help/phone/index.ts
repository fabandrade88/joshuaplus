// The guide of the phone app: a topic is a few cards, each with a picture of
// what to touch and a sentence or two. The desktop's help is one folder up.
import type { ComponentProps } from "svelte";
import type Icon from "../../components/Icon.svelte";
import type { MessageKey } from "../../i18n/en";
import type { Locale } from "../../i18n/index.svelte";
import { onAndroid } from "../../platform";
import type { SongScreenPart } from "../../songScreen.svelte";
import { phoneHelpDe } from "./de";
import { phoneHelpEn } from "./en";
import { phoneHelpPtBR } from "./pt-BR";
import type { PhoneHelp, Step, TopicId } from "./types";

export type { PhoneHelp, Step, TopicId, TopicText } from "./types";

export const phoneHelp: Record<Locale, PhoneHelp> = { en: phoneHelpEn, "pt-BR": phoneHelpPtBR, de: phoneHelpDe };

export type IconName = ComponentProps<typeof Icon>["name"];

/** What a card shows. `lit` is the part to touch, `tab` the part of a song's
 *  screen where it is. */
export type Picture = { tab?: SongScreenPart } & (
  | { kind: "button"; icon?: IconName; label: MessageKey; values?: Record<string, string>; second?: boolean }
  | { kind: "song"; lit: "song" | "separate" }
  | { kind: "working" }
  | { kind: "files" }
  | { kind: "title"; lit: "share" | "more" }
  | { kind: "mixer"; lit: "level" | "buttons" | "gear" }
  | { kind: "speed" }
  | { kind: "line"; label: MessageKey; value: string }
  | { kind: "switches"; labels: MessageKey[] }
  | { kind: "bars" }
  | { kind: "active" }
  | { kind: "controls"; lit?: "record" | "video" }
  | { kind: "takes"; lit: "play" | "more" }
  | { kind: "formats" }
  | { kind: "order" }
  | { kind: "icon"; icon: IconName }
);

export interface Topic {
  id: TopicId;
  icon: IconName;
  color: string;
  /** One for each step. */
  pictures: Picture[];
}

/** In the order in which somebody new needs them. */
export const TOPICS: Topic[] = [
  {
    id: "start",
    icon: "play",
    color: "var(--accent)",
    pictures: [
      { kind: "button", icon: "plus", label: "phone.import" },
      { kind: "song", lit: "song" },
      { kind: "controls", tab: "mix" },
      { kind: "button", icon: "spark", label: "phone.separateAll", tab: "mix" },
      { kind: "working" },
      { kind: "files" },
    ],
  },
  {
    id: "folders",
    icon: "folder",
    color: "var(--folder-violet)",
    pictures: [
      { kind: "button", icon: "folder", label: "phone.catalog.add", second: true },
      { kind: "song", lit: "separate" },
      { kind: "icon", icon: "reset" },
    ],
  },
  {
    id: "mix",
    icon: "volume",
    color: "var(--stem-guitar)",
    pictures: [
      { kind: "mixer", lit: "level", tab: "mix" },
      { kind: "mixer", lit: "buttons", tab: "mix" },
      { kind: "button", label: "phone.pan.title", second: true, tab: "mix" },
      { kind: "mixer", lit: "gear", tab: "mix" },
      { kind: "button", label: "phone.click.tap", second: true },
    ],
  },
  {
    id: "practice",
    icon: "loop",
    color: "var(--stem-piano)",
    pictures: [
      { kind: "speed", tab: "practice" },
      { kind: "bars" },
      { kind: "switches", labels: ["guide.chords", "guide.lyrics"], tab: "practice" },
      { kind: "active" },
    ],
  },
  {
    id: "record",
    icon: "record",
    color: "var(--danger)",
    pictures: [
      { kind: "icon", icon: "headphones" },
      { kind: "line", label: "phone.input.title", value: "USB", tab: "takes" },
      { kind: "controls", lit: "record" },
      { kind: "mixer", lit: "level", tab: "takes" },
      { kind: "takes", lit: "play", tab: "takes" },
      { kind: "takes", lit: "more", tab: "takes" },
    ],
  },
  {
    id: "video",
    icon: "video",
    color: "var(--stem-vocals)",
    pictures: [{ kind: "controls", lit: "video" }, { kind: "formats" }, { kind: "button", icon: "export", label: "phone.export.share" }],
  },
  {
    id: "lists",
    icon: "music",
    color: "var(--folder-green)",
    pictures: [{ kind: "button", icon: "plus", label: "phone.lists.new", second: true }, { kind: "order" }, { kind: "button", icon: "play", label: "phone.lists.play" }],
  },
  {
    id: "export",
    icon: "export",
    color: "var(--stem-acoustic)",
    pictures: [
      { kind: "title", lit: "share" },
      { kind: "button", icon: "export", label: "phone.export.share" },
    ],
  },
  {
    id: "care",
    icon: "help",
    color: "var(--stem-other)",
    pictures: [
      { kind: "icon", icon: "mic" },
      { kind: "icon", icon: "plug" },
      { kind: "title", lit: "more" },
      { kind: "button", icon: "folder", label: "phone.free", values: { size: "35 MB" }, second: true },
      { kind: "icon", icon: "trash" },
    ],
  },
];

export const topicOf = (id: string | undefined): Topic | undefined => TOPICS.find((t) => t.id === id);

/** What a card says on this phone. */
export function textOf(step: Step, android = onAndroid()): string {
  if (typeof step === "string") return step;
  return android ? step.android : step.iphone;
}

export interface Part {
  text: string;
  /** The name of a button. */
  button: boolean;
}

/** Puts the names of the buttons into a card's text. */
export function partsOf(text: string, name: (key: MessageKey) => string): Part[] {
  return text
    .split(/(\{[\w.]+\})/)
    .filter(Boolean)
    .map((part) => (part.startsWith("{") ? { text: name(part.slice(1, -1) as MessageKey), button: true } : { text: part, button: false }));
}
