/** Resolve labels at render time, after the application picks a language. */
export function english(): boolean {
  return document.documentElement.lang === "en";
}

export function t(zh: string, en: string): string {
  return english() ? en : zh;
}
