import { inEditor } from "../world/editor";

/** A sidebar can grow to the whole window without becoming a second desk.
 * Its navigation and conversation details always overlay the reading area. */
export const singleColumn = matchMedia(inEditor() && document.documentElement.dataset.placement === "sidebar"
  ? "all"
  : "(max-width: 760px)");
