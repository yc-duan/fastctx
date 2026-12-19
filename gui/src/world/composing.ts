import { attachStored, type PickedFile } from "./storage";
import { data } from "./data";
import { Channel, invoke } from "@tauri-apps/api/core";
import { uploadFile, type Progress } from "./page-upload";
import { closeDelivery, observe } from "./delivery";
import type { Address } from "./wire";
import type { ComposerAttachmentAdded, ComposerMutation, ComposerPiece, ComposerUpdated, ComposerUploadScope, ComposerWatching } from "./composer";

/** One transport for desktop and mobile; the resident's node owns every draft and release. */
export interface ComposerTransport {
  watchDocuments?: (known: readonly import("./composer-sync").DocumentVector[], piece: (piece: import("./composer-sync").NativePiece) => void) => Promise<import("./composer-sync").NativeWatching | null>;
  documentInput?: (id: number, input: import("./composer-sync").DocumentInput) => Promise<void>;
  syncText?: (input: import("./composer-sync").DocumentTextInput) => Promise<ComposerUpdated>;
  read(): Promise<ComposerUpdated>;
  update(mutation: ComposerMutation): Promise<ComposerUpdated>;
  watch(onPiece: (piece: ComposerPiece) => void): Promise<ComposerWatching>;
  unwatch(id: number): Promise<void>;
  attachFile(scope: ComposerUploadScope, file: import("./page-upload").SelectedFile, progress?: Progress, signal?: AbortSignal): Promise<ComposerAttachmentAdded>;
  attachStored?(scope:ComposerUploadScope,picked:PickedFile):Promise<ComposerAttachmentAdded>;
  attachPath(scope: ComposerUploadScope, path: string, sent: (bytes: number) => void): Promise<ComposerAttachmentAdded>;
}

export function composing(who: Address): ComposerTransport {
  const address = { residentId: who.resident, machineName: who.machine };
  return {
    watchDocuments: async (known, piece) => {
      const opened = await observe<import("./composer-sync").NativePiece, import("./composer-sync").NativeWatching | null>(
        "composer_watch_documents", { ...address, subscription: { version: 1, known } }, piece);
      // A node that takes text over this stream and nothing else, as every
      // node released before this one, is spoken to the way the interfaces
      // released with it speak to it: sends, the queue and attachments go
      // over the stream only to a node that says it takes them there.
      if (opened && !(opened.frame.kind === "state" && opened.frame.mutations === true)) {
        closeDelivery(opened.id);
        await invoke("unwatch", { id: opened.id });
        return null;
      }
      return opened;
    },
    documentInput: (id, input) => invoke("composer_document_input", { id, input }),
    syncText: (input) => invoke("composer_sync_text", { ...address, input }),
    read: () => invoke("composer_read", address),
    update: (mutation) => invoke("composer_update", { ...address, mutation }),
    watch: (onPiece) => observe<ComposerPiece, ComposerWatching>("composer_watch", address, onPiece),
    unwatch: (id) => { closeDelivery(id); return invoke("unwatch", { id }); },
    attachFile: (scope, file, progress, signal) => uploadFile(who.machine, file,
      { kind: "composer", resident: who.resident, scope }, progress, signal),
    attachStored: async (scope,{login,entry})=>{
      const answer=await attachStored(data,login,entry,{kind:"attach",home:who.machine,target:{kind:"resident",resident:who.resident},operation:scope.operation,composer:scope});
      if(!answer.composer)throw new Error("the shared draft did not confirm the file");
      return {attachment:answer.attachment,updated:{Ok:answer.composer}};
    },
    attachPath: (scope, path, sent) => {
      const pieces = new Channel<number>();
      pieces.onmessage = sent;
      return invoke("composer_attach_path", { ...address, operationId: scope.operation,
        target: scope.target, epoch: scope.epoch, path, sent: pieces });
    },
  };
}
