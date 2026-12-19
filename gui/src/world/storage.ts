// Account storage. A file's identity survives a move. A conversation's
// attachment id belongs to that one use and is never a file path.

import type { HubAccount, Login } from "./accounts";
import type { Attachment, UploadFile, UploadTarget } from "./attachments";
import type { ComposerUpdated, ComposerUploadScope } from "./composer";
import type { CopyHeld, DataCall, DataReply } from "./data";
import type { Address } from "./events";

export type History = { mode: "on_demand" } | { mode: "recent"; days: 3 | 7 | 30 | 90 } | { mode: "all" };
export interface StoragePolicy {
  files: "sender" | "designated";
  computer: string | null;
  archive: string | null;
  history: History;
  devices: Record<string, History>;
  pinned: Record<string, string[]>;
  cache_days: number | null;
  cache_mib: number | null;
}

export interface Device {
  id: string;
  name: string;
  computer: boolean;
  here: boolean;
  direct: boolean;
  online: boolean;
}

export interface StorageView {
  hub: string;
  network: string;
  account: string;
  supported: boolean;
  default_computer: string | null;
  version: number | null;
  devices: Device[];
  policy: StoragePolicy;
}

interface Use {
  conversation: Address;
  attachment: string;
}

export interface StoredFile {
  original: { account: HubAccount; opened: number; id: string };
  file: UploadFile;
  computer: string;
  name: string;
  created: string;
  kept: boolean;
  received: "local" | "direct" | "relay";
  first: Use;
  uses: Use[];
}

export interface FileEntry {
  version: number;
  file: StoredFile;
}

/** An original selected for a draft. It stays on its storage computer. */
export interface PickedFile {
  login: Login;
  entry: FileEntry;
}

export interface Conversation {
  key: string;
  resident: string;
  machine: string;
  agent: string;
  title: string;
  project: string | null;
  archived: boolean;
  active_ms: number;
  local: boolean;
  readable: boolean;
  bytes: number;
  cached: CopyHeld | null;
}

export interface Directory<T> {
  entries: T[];
  after: string | null;
}

export type Change =
  | { kind: "move" }
  | { kind: "attach"; home: string; target: UploadTarget; operation: string; composer: ComposerUploadScope | null };

export type StorageRequest =
  | { action: "settings" }
  | { action: "save"; expected: number | null; policy: StoragePolicy }
  | { action: "files"; after: string | null }
  | { action: "file"; id: string }
  | { action: "keep"; id: string; expected: number; kept: boolean }
  | { action: "delete"; id: string; expected: number }
  | { action: "transfer"; transfer: { computer: string; id: string; expected: number; change: Change } };

export type StorageAnswer =
  | { result: "settings"; view: StorageView }
  | { result: "files"; page: Directory<FileEntry> }
  | { result: "changed"; entry: FileEntry | null }
  | { result: "attached"; attachment: Attachment; composer: ComposerUpdated | null };

export type AskData = (call: DataCall) => Promise<DataReply>;

export async function storage(ask: AskData, login: Login, request: StorageRequest): Promise<StorageAnswer> {
  const reply = await ask({ do: "storage", hub: login.hubName, account: login.account, request });
  if (reply.data !== "storage") throw new Error("unexpected storage reply");
  if (reply.answer.result === "settings" && (reply.answer.view.network !== login.hub || reply.answer.view.account !== login.account)) {
    throw new Error("the account changed");
  }
  return reply.answer;
}

export async function attachStored(ask: AskData, login: Login, entry: FileEntry, change: Extract<Change, { kind: "attach" }>) {
  const { file, version } = entry;
  const answer = await storage(ask, login, {
    action: "transfer",
    transfer: { computer: file.computer, id: file.original.id, expected: version, change },
  });
  if (answer.result !== "attached") throw new Error("expected an attachment");
  return answer;
}

export function asAttachment(stored: StoredFile): Attachment {
  const { attachment, conversation } = stored.uses[0] ?? stored.first;
  return {
    ...stored.file,
    id: attachment,
    original: stored.original,
    owner: { machine: stored.name, resident: conversation.resident },
    conversation,
    town: null,
    path: "",
  };
}
