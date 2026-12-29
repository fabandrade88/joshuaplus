// Keeps the screen on while the phone app works: a phone pauses an app whose
// screen turned off, and the separation would stop with it.
let wanted = false;
let lock: WakeLockSentinel | null = null;

async function apply(): Promise<void> {
  if (!wanted) {
    const held = lock;
    lock = null;
    await held?.release().catch(() => {});
  } else if ((!lock || lock.released) && document.visibilityState === "visible") {
    // Refused in low-power mode, and missing on older systems: the app only
    // loses the convenience.
    lock = await navigator.wakeLock?.request("screen").catch(() => null);
    if (!wanted) await apply(); // no longer needed by the time it was granted
  }
}

export function keepScreenOn(on: boolean): void {
  wanted = on;
  void apply();
}

/** The system drops the lock when the app goes to the background. */
export function watchScreen(): () => void {
  const again = () => void apply();
  document.addEventListener("visibilitychange", again);
  return () => {
    document.removeEventListener("visibilitychange", again);
    keepScreenOn(false);
  };
}
