import type { Focus } from "../world/focus";

/** Before a conversation has an id, its text and the context the user
 * chose are inseparable. Browser File objects stay in their original tray. */
export interface OpeningDraft {
  key: string;
  text: string;
  pick: string | null;
  model: string | null;
  effort: string | null;
  focus: Focus;
  privateChat: boolean;
  town: string | null;
  mcpOff: string[];
}

export type OpeningOffer = OpeningDraft | "busy" | "attachments" | null;
