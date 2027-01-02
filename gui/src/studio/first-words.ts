import type { Page } from "../app/shell";
import type { OpeningDraft, OpeningOffer } from "../app/opening-draft";
import { NewTalk } from "../app/new-talk";
import { t } from "../labels";
import { post } from "./transport";

type Exchange = { ticket: string; action: "offer" | "accept" | "moved"; words?: OpeningOffer };

/** Move, don't synchronize, a new conversation's local draft. A change
 * on either side of the handoff keeps the original draft intact. */
export function firstWords(current: () => Page | null) {
  let sent: { page: NewTalk; ticket: string; words: OpeningDraft } | null = null;
  const clear = () => { sent = null; };
  window.addEventListener("fastctx-locked", clear);
  window.addEventListener("fastctx-page", clear);
  window.addEventListener("fastctx-first", async (event) => {
    const { action, ticket, words } = (event as CustomEvent<Exchange>).detail;
    const page = current();
    if (!(page instanceof NewTalk) || !ticket) return;
    if (action === "offer") {
      const offer = page.offerOpening();
      sent = offer && typeof offer === "object" ? { page, ticket, words: offer } : null;
      post({ event: "first", ticket, words: offer });
    } else if (action === "moved") {
      if (sent?.ticket !== ticket || sent.page !== page) return;
      page.releaseOpening(sent.words);
      clear();
    } else if (action === "accept" && words) {
      const accepted = typeof words === "object" && await page.takeOpening(words);
      if (!accepted && current() === page) {
        page.openingNotice(words === "attachments"
          ? t("含附件的草稿保留在原处，请在那里继续。", "Continue in the original view to keep your attachments.")
          : words === "busy"
            ? t("原窗口正在开始对话。", "The conversation is starting in the original view.")
            : t("未覆盖这里的选择，草稿保留在原处。", "The original draft is still in the other view. Nothing here was replaced."));
      }
      post({ event: "first", ticket, accepted });
    }
  });
}
