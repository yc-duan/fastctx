import { invoke } from "@tauri-apps/api/core";
import { inShell } from "../world/bridge";
import type { PickedDocument } from "../world/page-upload";

/** Keep the initiating draft even if the view changes during selection. */
export function pickFiles(input: HTMLInputElement, chosen: (files: PickedDocument[]) => void, failed: (message: string) => void): void {
  const android = /Android/i.test(navigator.userAgent);
  if (!inShell() || (!android && input.accept === "image/*")) {
    input.click();
    return;
  }
  const selection = android
    ? invoke<{ files: PickedDocument[] }>("plugin:android-world|pick_documents", { images: input.accept === "image/*" }).then(
        (result) => result.files
      )
    : invoke<PickedDocument[]>("pick_attachments");
  void selection
    .then((files) => {
      if (files.length && input.isConnected) chosen(files);
    })
    .catch((error: unknown) => failed(String(error)));
}
