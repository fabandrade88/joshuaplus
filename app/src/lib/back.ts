// Android's back gesture does what the back button on the screen does. Where
// no screen has one, the system closes the app, with its own animation.
import { onBackButtonPress } from "@tauri-apps/api/app";
import { onAndroid } from "./platform";

/** The button that leaves what is on the screen: it is marked `data-back`.
 *  The last one belongs to what was opened last. */
export function backButton(root: ParentNode): HTMLButtonElement | null {
  return [...root.querySelectorAll<HTMLButtonElement>("button[data-back]")].at(-1) ?? null;
}

/** Follows the gesture as long as there is a button to press. */
export function followBack(root: HTMLElement): () => void {
  if (!onAndroid()) return () => {};
  let listening: ReturnType<typeof onBackButtonPress> | null = null;
  // A button that cannot be pressed now, as during a recording, still holds
  // the screen.
  const press = () => backButton(root)?.click();
  const look = () => {
    const needed = backButton(root) !== null;
    if (needed && !listening) {
      listening = onBackButtonPress(press);
    } else if (!needed && listening) {
      void listening.then((l) => l.unregister());
      listening = null;
    }
  };
  const watcher = new MutationObserver(look);
  watcher.observe(root, { childList: true, subtree: true });
  look();
  return () => {
    watcher.disconnect();
    void listening?.then((l) => l.unregister());
  };
}
