// Virtualization keeps a whole activity group in place. Within that group
// an earlier call can still finish or expand above the row just pressed.
// Measure only the row's offset inside its group, never a scroll coordinate.
export class StepAnchor {
  private held: { group: HTMLElement; row: HTMLElement; key: string; offset: number } | null = null;

  pin(row: HTMLElement): void {
    const group = row.closest<HTMLElement>(".block-activity");
    const key = row.dataset.row;
    if (!group || !key || !row.isConnected) return;
    this.held = { group, row, key, offset: row.getBoundingClientRect().top - group.getBoundingClientRect().top };
  }

  release(): void { this.held = null; }

  get group(): HTMLElement | undefined { return this.held?.group; }

  /** A row redrawn for its completed result keeps its own logical key. */
  take(): number {
    const held = this.held;
    if (!held) return 0;
    const row = held.row.isConnected ? held.row
      : held.group.querySelector<HTMLElement>(`[data-row="${CSS.escape(held.key)}"]`);
    if (!held.group.isConnected || !row || !held.group.contains(row) || !row.offsetHeight) {
      this.release();
      return 0;
    }
    held.row = row;
    const offset = row.getBoundingClientRect().top - held.group.getBoundingClientRect().top;
    const distance = offset - held.offset;
    held.offset = offset;
    return distance;
  }
}
