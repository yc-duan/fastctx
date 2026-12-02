// What a holder reads of a sealed conversation's archive, to look at the
// sheet it is read in with: the turns of a specimen conversation, as its
// machine would send them (`agent-pause-risk-control`).

import type { Address } from "../world/events";
import type { ArchiveRead } from "../world/risk";
import { specimens } from "./sessions";

export function specimenArchive(address: Address): ArchiveRead {
  return {
    resident: address.resident,
    event: "ev-5ea1",
    sealed_at: "2026-10-04T11:42:00Z",
    made_at: "2026-10-04T11:42:31Z",
    whole: true,
    found: true,
    events: specimens.claude!().events,
    earlier: 3,
    later: 0,
  };
}
