import * as vscode from "vscode";
import { randomBytes } from "node:crypto";
import type { Preferences } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };

export type Placement = "sidebar" | "editor" | "card";
export type Container = vscode.WebviewView | vscode.WebviewPanel;

export function reveal(container: Container, preserveFocus = false) {
  if ("reveal" in container) container.reveal(undefined, preserveFocus);
  else container.show(preserveFocus);
}

const choices = {
  language: ["zh", "en", "auto"],
  theme: ["auto", "warm-white", "warm-black", "ink-black"],
  sendKey: ["modified", "enter"],
  textSize: [15, 16, 17, 18],
  motion: ["always", "system", "off"],
  notifications: [true, false],
} as const;

export function preference(key: unknown, value: unknown) {
  if (typeof key !== "string" || !Object.hasOwn(choices, key)) return;
  const allowed: readonly unknown[] = choices[key as keyof typeof choices];
  if (allowed.includes(value))
    return vscode.workspace.getConfiguration("fastctx").update(key, value, vscode.ConfigurationTarget.Global);
}

export function config(): Preferences {
  const s = vscode.workspace.getConfiguration("fastctx");
  const theme = s.get<string>("theme");
  const lang = s.get<string>("language", "auto");
  const size = s.get<number>("textSize", 16);
  const motion = s.get<string>("motion");
  const light = [vscode.ColorThemeKind.Light, vscode.ColorThemeKind.HighContrastLight].includes(
    vscode.window.activeColorTheme.kind,
  );
  const chosen = theme === "warm-white" || theme === "warm-black" || theme === "ink-black" ? theme : null;
  return {
    lang: lang === "zh" || (lang === "auto" && vscode.env.language.toLowerCase().startsWith("zh")) ? "zh" : "en",
    theme: chosen ?? (light ? "warm-white" : "warm-black"),
    autoTheme: !chosen,
    sendKey: s.get<string>("sendKey", "enter") === "modified" ? "modified" : "enter",
    textSize: size === 15 || size === 17 || size === 18 ? size : 16,
    motion: motion === "off" || motion === "system" ? motion : "always",
    notifications: s.get<boolean>("notifications") !== false,
  };
}

export const label = (zh: string, en: string): string => config().lang === "zh" ? zh : en;

export function page(webview: vscode.Webview, root: vscode.Uri, placement: Placement): string {
  const file = (name: string) => webview.asWebviewUri(vscode.Uri.joinPath(root, name)).toString();
  const nonce = randomBytes(18).toString("base64");
  const origin = webview.cspSource;
  const { lang, theme, textSize } = config();
  return `<!doctype html><html lang="${lang}" data-theme="${theme}" data-fastctx-client="studio" data-placement="${placement}" style="--body-size:${textSize}px"><head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${origin} data: blob:; style-src ${origin} 'unsafe-inline'; font-src ${origin} data:; script-src 'nonce-${nonce}' ${origin}; media-src blob: data:; worker-src blob: ${origin}; object-src 'none'; base-uri 'none'; form-action 'none'">
    <link rel="stylesheet" href="${file("studio.css")}"><title>Fastctx</title></head>
    <body><div id="app"></div><script type="module" nonce="${nonce}" src="${file("studio.js")}"></script></body></html>`;
}

export function webLink(url: unknown) {
  if (typeof url !== "string" || !/^https?:\/\//i.test(url) || url.length > 8192) return;
  const target = vscode.Uri.parse(url, true);
  if (/^https?$/i.test(target.scheme) && target.authority) return vscode.env.openExternal(target);
}
