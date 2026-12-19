/** Group the first burst of partial responses into a single paint. A slow
 *  computer cannot block faster ones, and a complete read never waits. */
export class FirstReading {
  private finished = false;
  private timer: number | undefined;

  constructor(private readonly release: () => void) {}

  hold(partial: boolean): boolean {
    if (this.finished) return false;
    if (!partial) {
      this.stop();
      return false;
    }
    this.timer ??= window.setTimeout(() => {
      this.stop();
      this.release();
    }, 480);
    return true;
  }

  reset(): void {
    this.stop();
    this.finished = false;
  }

  stop(): void {
    this.finished = true;
    window.clearTimeout(this.timer);
    this.timer = undefined;
  }
}
