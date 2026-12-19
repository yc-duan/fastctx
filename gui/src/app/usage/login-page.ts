// Only the way to draw the usage chart belongs to this device. The
// selected login, person, time span and quantities stay out of this record.
const KEY = "usage.view";

interface Display {
  chart: "days" | "weeks" | "year" | "hours";
  unit: "quota" | "tokens";
}

function chartOf(tab: unknown): Display["chart"] {
  switch (tab) {
    case "calendar": return "year";
    case "punch": return "hours";
    case "daily":
    case "weeks": return "weeks";
    default: return "days";
  }
}

export function usageDisplay(): Display {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return { chart: chartOf(stored?.tab), unit: stored?.unit === "tokens" ? "tokens" : "quota" };
  } catch {
    return { chart: "days", unit: "quota" };
  }
}

export function keepUsageDisplay({ chart, unit }: Display): void {
  // Preserve the names understood by releases with a separate calendar.
  const tab = chart === "hours" ? "punch" : chart === "year" ? "calendar" : chart;
  try {
    localStorage.setItem(KEY, JSON.stringify({ tab, unit: unit === "quota" ? "usd" : unit }));
  } catch {
    // The current view is still usable without device storage.
  }
}
