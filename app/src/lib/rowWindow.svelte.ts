// Which rows of a long list are near the screen, kept up to date while it is
// scrolled. Every row has the same height.
import { visibleRows } from "./catalogRows";

export class RowWindow {
  /** Until a row is measured; it follows the system's text size. */
  rowHeight = $state(64);
  first = $state(0);
  last = $state(0);

  /** Call it while the component that shows the list is set up. */
  constructor(
    private readonly list: () => HTMLElement | undefined,
    private readonly scroller: () => HTMLElement | undefined,
    private readonly count: () => number,
  ) {
    $effect(() => this.update());
    $effect(() => {
      const box = this.scroller();
      if (!box) return;
      const update = () => this.update();
      box.addEventListener("scroll", update, { passive: true });
      // Other parts of the screen that grow or shrink move the list.
      const resized = new ResizeObserver(update);
      resized.observe(box);
      if (box.firstElementChild) resized.observe(box.firstElementChild);
      return () => {
        box.removeEventListener("scroll", update);
        resized.disconnect();
      };
    });
  }

  private update(): void {
    const [list, scroller] = [this.list(), this.scroller()];
    if (!list || !scroller) return;
    this.rowHeight = list.firstElementChild?.getBoundingClientRect().height || this.rowHeight;
    const above = scroller.getBoundingClientRect().top - list.getBoundingClientRect().top;
    [this.first, this.last] = visibleRows(above, scroller.clientHeight, this.rowHeight, this.count());
  }
}
