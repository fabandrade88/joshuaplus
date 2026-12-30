/** One card of the phone's guide. `{phone.import}` stands for the name of
 *  that button, as the app shows it. */
export type Step = string | { iphone: string; android: string };

export interface TopicText {
  title: string;
  /** What it is good for, in the list of topics. */
  line: string;
  steps: Step[];
}

export type TopicId = "start" | "folders" | "mix" | "practice" | "record" | "video" | "lists" | "export" | "care";

export type PhoneHelp = Record<TopicId, TopicText>;
