import type { Address } from "../world/wire";
import type { Filter } from "./collection";

/** One in-window trip to a citation. No quotes, articles or search strings
 * go into the URL, browser history or device storage. */
export interface Bookmark {
  account: string;
  project: string;
  version: number | null;
  topic: number;
  citation: number;
  query: string;
  filter: Filter;
  matches?: number[];
  listTop: number;
  articleTop: number;
}

export interface MemoryNavigation {
  returning: Bookmark | null;
  open(address: Address, turn: string | null, from: Bookmark): void;
}
