// Login snapshots from older clients are scoped too coarsely to reuse.
// Clear them together with cached usage when access changes.
const KEPT = "kept-logins";

export function clearLoginCache(): void {
  try {
    for (const name of Object.keys(localStorage)) {
      if (name === KEPT || name.startsWith(KEPT + ":") || name === "kept-days" || name.startsWith("kept-days:")) localStorage.removeItem(name);
    }
  } catch {
    // The new reader cannot see entries for the previous scope.
  }
}
