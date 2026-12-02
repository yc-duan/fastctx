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
  /** Letting go: of the subject exactly as named, as the holder saw its
   *  pause, its name itself where it names no opening. */
  as_seen?: boolean;
}

/** A conversation sealed for good. */
export interface Sealed {
  at: Timestamp;
  event: string;
  login?: string;
}

/** A conversation sealed in a pause event, as one who holds its machine is
 *  told of it: its name as it was sealed, when, and whether its archive is
 *  made. */
export interface SealedOn {
  resident: string;
  at: Timestamp;
  /** Its name as it was sealed, where it had one. */
  name?: string;
  /** Whether its archive is made, and may be read. */
  archived: boolean;
  /** Its originals were deleted since: its archive is what is left of it. */
  gone?: boolean;
}

/** One pause Claude's safety classifier set on a subject's use of a login,
 *  from the first conversation it stopped until a holder let the pause go:
 *  what a holder of the login's machine reads of it. */
export interface PauseEvent {
  subject: Subject;
  /** When the classifier first paused it. */
  at: Timestamp;
  /** When a holder let it go, and who where that is known; none while it
   *  stands. */
  let_go?: { at: Timestamp; by?: { hub: string; account: string } };
  /** The conversations sealed in it, the first first. */
  sealed: SealedOn[];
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
  | { kind: "no_sessions" }
  | { kind: "not_held"; path: string }
  | { kind: "altered"; path: string };

/** What a holder reads of a sealed conversation's archive: the turns about
 *  the event that sealed it, what was attached shown as a placeholder. */
export interface ArchiveRead {
  resident: string;
  event: string;
  sealed_at: Timestamp;
  made_at?: Timestamp;
  whole: boolean;
  short?: ArchiveShort[];
  /** Whether the event's own record was found; where it was not, nothing is
   *  shown, and `short` says why. */
  found: boolean;
  events: SessionEvent[];
  earlier: number;
  later: number;
  /** When the event's own record was written. */
  trigger_at?: Timestamp;
  /** Whether the event's turn was cut to the most one reading carries. */
  cut?: boolean;
  /** How many of the records shown could not be made out. */
  unread?: number;
}

/** Whether a pause of `pause` is of the account `account` of `hub`. */
export function pauseOf(pause: Subject, hub: string, account: string): boolean {
  return pause.kind === "account" && pause.hub === hub && pause.account === account;
}
