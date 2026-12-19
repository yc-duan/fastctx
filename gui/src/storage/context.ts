// One view of storage belongs to one signed-in account. Async results are
// never applied to a different account or a page that was left meanwhile.
import type { Confirm } from "../app/confirm";
import type { Store } from "../app/store";
import type { Login } from "../world/accounts";
import type { Attachment } from "../world/attachments";
import type { RetentionAsking } from "../world/retention";
import type { AskData, StoragePolicy, StorageAnswer, StorageRequest, StorageView } from "../world/storage";
import type { Section, Words } from "./shared";

export interface Options {
  title: string;
  english: boolean;
  store: Store;
  head(title: string, actions?: string): string;
  tab: Section;
  target?: { hub: string; account: string; device: string } | undefined;
  canStart(): boolean;
  showing(tab: Section): void;
  desktop: boolean;
  confirm: Confirm;
  ask: AskData;
  cache: { size(): Promise<number>; clear(): Promise<void> };
  save(attachment: Attachment, progress: (bytes: number) => void, signal: AbortSignal): Promise<boolean>;
  open(attachment: Attachment, progress: (bytes: number) => void, signal: AbortSignal): Promise<void>;
  retention: RetentionAsking;
  forget(resident: string, machine: string): Promise<import("../world/management").Forgetting>;
  live: boolean;
}

export interface Context {
  readonly options: Options;
  readonly login: Login;
  readonly t: Words;
  readonly view: StorageView;
  current(): boolean;
  request(action: StorageRequest): Promise<StorageAnswer>;
  change(edit: (policy: StoragePolicy) => void): Promise<void>;
  show(tab: Section, computer?: string): void;
  report(message: string, problem?: boolean): void;
  error(error: unknown): void;
  forget(id: string, machine: string): Promise<import("../world/management").Forgetting>;
}

export interface Panel {
  element: HTMLElement;
  changed(): void;
  leave(): void;
}
