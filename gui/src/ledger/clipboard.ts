import { t } from "../labels";
import { say } from "./state";

/** Show success only once the system clipboard accepted the text. */
export async function copyLabel(text: string, confirmation?: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    say(t("无法写入剪贴板，请手动复制","Clipboard unavailable. Select the text to copy it."));
    return false;
  }
  if (confirmation) say(confirmation);
  return true;
}
