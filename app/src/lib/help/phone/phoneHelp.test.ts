import { describe, expect, it } from "vitest";
import { catalogs, format } from "../../i18n/index.svelte";
import type { MessageKey } from "../../i18n/en";
import { TOPICS, partsOf, phoneHelp, textOf, topicOf } from "./index";

const LONGEST = 200;

describe("the phone's guide", () => {
  for (const [locale, topics] of Object.entries(phoneHelp)) {
    const names = catalogs[locale as keyof typeof catalogs];

    it(`${locale} has a text for every picture`, () => {
      expect(Object.keys(topics).sort()).toEqual(TOPICS.map((t) => t.id).sort());
      for (const { id, pictures } of TOPICS) expect(topics[id].steps.length, id).toBe(pictures.length);
    });

    it(`${locale} names buttons that exist, on cards that fit a small phone`, () => {
      for (const topic of Object.values(topics)) {
        expect(topic.title && topic.line).toBeTruthy();
        for (const step of topic.steps) {
          for (const android of [false, true]) {
            const parts = partsOf(textOf(step, android), (key) => names[key]);
            for (const part of parts) expect(part.text, textOf(step, android)).toMatch(/^[^{}]+$/);
            expect(parts.map((p) => p.text).join("").length, textOf(step, android)).toBeLessThanOrEqual(LONGEST);
          }
        }
      }
    });

    it(`${locale} never names the other system`, () => {
      for (const step of Object.values(topics).flatMap((t) => t.steps)) {
        expect(textOf(step, false)).not.toMatch(/android|google/i);
        expect(textOf(step, true)).not.toMatch(/iphone|ipad|icloud|apple/i);
      }
    });
  }

  it("shows buttons as the app does", () => {
    for (const { label, values } of TOPICS.flatMap((t) => t.pictures).filter((p) => p.kind === "button")) {
      expect(format(catalogs.en[label], values)).not.toMatch(/[{}]/);
    }
  });

  it("puts the names of buttons into the text", () => {
    const name = (key: MessageKey) => catalogs.en[key];
    expect(partsOf("Tap {phone.lists.new} now.", name)).toEqual([
      { text: "Tap ", button: false },
      { text: "New playlist", button: true },
      { text: " now.", button: false },
    ]);
    expect(partsOf("Plain.", name)).toEqual([{ text: "Plain.", button: false }]);
  });

  it("finds a topic", () => {
    expect(topicOf("record")?.id).toBe("record");
    expect(topicOf(undefined)).toBeUndefined();
  });
});
