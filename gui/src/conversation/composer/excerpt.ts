/** Use the normal input path for both local first words and shared drafts.
 * Keep any selection intact and never synthesize a send key. */
export function insertExcerpt(input: HTMLTextAreaElement, text: string): boolean {
  if (input.readOnly || input.disabled || !input.isConnected) return false;
  const { value, selectionEnd } = input;
  const before = value.slice(0, selectionEnd);
  const after = value.slice(selectionEnd);
  const inserted = (before && !before.endsWith("\n") ? "\n" : "") + text.replace(/\r\n?/g, "\n") + (after.startsWith("\n") ? "" : "\n");
  input.setRangeText(inserted, selectionEnd, selectionEnd, "end");
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.focus();
  return true;
}
