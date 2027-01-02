import { NewTalk } from "../app/new-talk";
import { Sheet } from "../app/confirm";
import { workbenchShown } from "../app/workbench-shown";
import type { Page } from "../app/shell";
import { Desk } from "../desk/desk";
import { t } from "../labels";
import type { ContextPiece } from "../world/editor-api";

function recipient(page: Page | null) {
  if (page instanceof Desk) return page.recipient;
  return page instanceof NewTalk ? page : null;
}

/** An explicit editor selection is a preview until the user has confirmed
 * its destination. Changing panes or losing access cancels that choice. */
export class Excerpt {
  private readonly sheet = new Sheet("studio-excerpt");
  private pending?: ContextPiece;

  clear() {
    delete this.pending;
    this.sheet.dismiss();
  }

  request(piece: ContextPiece, page: Page | null): boolean {
    this.clear();
    if (!recipient(page) && workbenchShown.on.peek()) {
      this.pending = piece;
      return true;
    }
    this.review(piece, page);
    return false;
  }

  page(page: Page) {
    const piece = this.pending;
    this.clear();
    if (piece) this.review(piece, page);
  }

  private review(piece: ContextPiece, page: Page | null) {
    const sheet = this.sheet;
    const target = recipient(page);
    sheet.body.innerHTML = sheet.head(piece.label, t("取消", "Cancel")) + `
      <div class="excerpt-content scroller">
        <div class="excerpt-path" dir="auto"></div>
        <pre class="scroller" dir="auto" hidden></pre>
      </div>
      <p class="confirm-what"></p>
      <footer class="sheet-foot"><span></span><button class="sheet-go" type="submit"></button></footer>`;
    sheet.body.querySelector(".excerpt-path")!.textContent = piece.preview?.file ?? piece.body;
    if (piece.preview) {
      const sample = sheet.body.querySelector("pre")!;
      sample.hidden = false;
      sample.textContent = piece.preview.code;
    }
    const note = sheet.body.querySelector("p")!;
    note.textContent = !target ? t("请先打开一段对话。", "Open a conversation first.")
      : target instanceof NewTalk ? t("只加入这份新对话草稿，不会发送。", "Add to the new draft without sending it.")
      : t("草稿在可查看本对话的设备间同步，不会自动发送。", "Drafts sync between devices with access to this conversation. Nothing is sent.");
    const button = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
    button.textContent = target && !(target instanceof NewTalk) ? t("加入共享草稿", "Add to shared draft") : t("加入草稿", "Add to draft");
    button.disabled = !target;
    sheet.body.onsubmit = (event) => {
      event.preventDefault();
      if (!target || button.disabled) return;
      if (target !== recipient(page) || !target.addExcerpt(piece.body)) {
        note.textContent = t("这份草稿目前不可用，请重新选择。", "The draft is unavailable. Choose a destination again.");
        return;
      }
      button.disabled = true;
      sheet.dialog.addEventListener("close", () => {
        if (sheet.dialog.open || target !== recipient(page)) return;
        target.element.querySelector<HTMLTextAreaElement>(".composer-field textarea, .new-talk-composer textarea")?.focus({ preventScroll: true });
      }, { once: true });
      sheet.close();
    };
    sheet.show();
  }
}
