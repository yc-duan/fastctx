// The interface changes availability, never selects targets on behalf of
// a model. Windows, desktop inputs and screen contents stay out of the UI API.
export type DesktopControl =
  | { do: "read" }
  | { do: "setup"; machine: string }
  | { do: "access"; machine: string; enabled: boolean };

export interface Computer { name: string; online: boolean; supported: boolean }

export type DesktopIssue = "older" | "windows_only" | "offline" | "not_installed" | "sign_in" | "start_app" | "enable"
  | "locked" | "busy" | "expired" | "changed" | "cancelled" | "denied" | "app_declined" | "unavailable" | "no_access" | "uncertain"
  | "observe_again" | "invalid_input" | "disabled";

export type DesktopReport =
  | { state: "panel"; computers: Computer[]; active: { machine: string } | null }
  | { state: "configured" }
  | { state: "updated"; enabled: boolean }
  | { state: "unavailable"; reason: DesktopIssue };
