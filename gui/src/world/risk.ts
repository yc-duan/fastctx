// Pauses of a subject's use of an agent's login, seals of what Claude's
// safety classifier stopped, and a holder's reading of a sealed
// conversation's archive (`agent-pause-risk-control`), as
// `fastctx_types::risk` sends them.

import type { SessionEvent } from "./events";
import type { Address, Timestamp } from "./wire";

/** Whose use of a login a pause is of: an account of a hub, as opened when
 *  `opened` says where that is known, or the machine's own use. */
export type Subject = { kind: "account"; hub: string; account: string; opened?: Timestamp } | { kind: "here" };

/** Who paused a subject's use of a login, or let it go, last. */
export type Cause = { kind: "holder"; hub: string; account: string; op: string } | { kind: "event"; event: string };

/** How a subject's use of a login stands where the login is. */
export interface PauseState {
  subject: Subject;
  /** Counts up each time the subject is paused anew. */
  version: number;
  paused: boolean;
  since: Timestamp;
  cause: Cause;
}

/** What a holder asks of a subject's use of a login. */
export interface PauseAsk {
  subject: Subject;
  pause: boolean;
  /** The pause let go, as the holder saw it; none to pause. */
  version?: number;
  /** The holder's name for this asking: asked again, it is done once. */
  op: string;
}

/** A conversation sealed for good. */
export interface Sealed {
  at: Timestamp;
  event: string;
  login?: string;
}

/** A conversation whose work stopped for good, as the one it worked for was
 *  sealed. */
export interface Stopped {
  at: Timestamp;
  source?: Address;
}

/** Why an archive does not hold every record of its conversation whole. */
export type ArchiveShort =
  | { kind: "making" }
  | { kind: "deleting" }
  | { kind: "link"; path: string }
  | { kind: "no_evidence"; missing?: number; of?: number }
  | { kind: "no_login" }
  | { kind: "unread"; path: string }
  | { kind: "gone"; path: string }
  | { kind: "no_sessions" };

/** What a holder reads of a sealed conversation's archive: the turns about
 *  the event that sealed it, what was attached shown as a placeholder. */
export interface ArchiveRead {
  resident: string;
  event: string;
  sealed_at: Timestamp;
  made_at?: Timestamp;
  whole: boolean;
  short?: ArchiveShort[];
  found: boolean;
  events: SessionEvent[];
  earlier: number;
  later: number;
}

/** Whether a pause of `pause` is of the account `account` of `hub`. */
export function pauseOf(pause: Subject, hub: string, account: string): boolean {
  return pause.kind === "account" && pause.hub === hub && pause.account === account;
}
