// This module is bound only in the VS Code bundle. It owns the one webview
// capability and never puts it or a generic command API on window.
import type { Destination, Location, Preferences } from "../world/editor-api";
import { editorVisibility } from "../world/visibility";

interface Api {
  postMessage(message: unknown): void;
  getState(): Location | undefined;
  setState(state: Location): void;
}
declare function acquireVsCodeApi(): Api;

interface Runtime {
  version: string;
  node: string;
  service: boolean;
  window: boolean;
  machine: string;
}
interface Hello extends Location {
  event: "started";
  config: Preferences;
  info: Runtime;
  epoch: number;
  card?: string;
  visible?: boolean;
}

let api: Api;
let owner = 0;
let ready = false;
let number = 0;
let nextChannel = 0;
let info: Runtime;
const events = new EventTarget();
const channels = new Map<number, (message: unknown) => void>();
const pending = new Map<number, {
  resolve(value: unknown): void;
  reject(error: unknown): void;
  opened: number[];
}>();

export class Channel<T> {
  onmessage: (item: T) => void;
  constructor(listener: (item: T) => void = () => {}) {
    this.onmessage = listener;
  }
  bind() {
    const id = ++nextChannel;
    channels.set(id, (item: unknown) => this.onmessage(item as T));
    return id;
  }
}

export function post(data: object): void {
  api.postMessage({ ...data, epoch: owner });
}
export const documentToEditor = (source: Destination) => post({ event: "document", source });
export const openUrl = (url: string) => post({ event: "link", url });
export const getVersion = async () => info.version;
export const configuration = () => info;
export const getCurrentWindow = (): never => { throw new Error("VS Code owns the window frame."); };
export const getCurrentWebview = (): never => { throw new Error("Use the native editor picker or drop a file."); };

export async function listen(name: string, handler: () => void) {
  events.addEventListener(name, handler);
  return () => events.removeEventListener(name, handler);
}

function base64(body: Uint8Array) {
  let encoded = "";
  for (let at = 0; at < body.length; at += 32768) {
    encoded += String.fromCharCode(...body.subarray(at, at + 32768));
  }
  return btoa(encoded);
}

export async function invoke<T>(command: string, values?: Record<string, unknown> | Uint8Array, options?: { headers: { ticket: string } }): Promise<T> {
  if (!ready) throw { message: "Fastctx disconnected.", unconfirmed: true };
  if (command === "board_close") {
    post({ event: "closeCard" });
    return undefined as T;
  }
  const args: Record<string, unknown> = {};
  const opened: number[] = [];
  if (values instanceof Uint8Array) {
    if (command !== "upload_slice" || values.byteLength > 1 << 20) throw new Error("Invalid upload slice.");
    args.ticket = Number(options?.headers.ticket);
    args.data = base64(values);
  } else {
    for (const [key, value] of Object.entries(values ?? {})) {
      if (value instanceof Channel) {
        const channel = value.bind();
        opened.push(channel);
        args[key] = { channel };
      } else if (value !== undefined) args[key] = value;
    }
  }
  const id = ++number;
  return new Promise<T>((resolve, reject) => {
    pending.set(id, { resolve: (value) => resolve(value as T), reject, opened });
    try {
      post({ event: "invoke", id, command, args });
    } catch (error) {
      for (const key of opened) channels.delete(key);
      pending.delete(id);
      reject(error);
    }
  });
}

function failed(why: string, paused = false) {
  ready = false;
  channels.clear();
  for (const item of pending.values()) item.reject({ message: why, unconfirmed: true });
  pending.clear();
  const zh = document.documentElement.lang.startsWith("zh");
  const card = document.createElement("dialog");
  card.className = "studio-error";
  const title = document.createElement("h2");
  title.textContent = paused ? zh ? "本机 Fastctx 已暂停" : "Local Fastctx is paused" :
    zh ? "本机连接已中断" : "Local connection interrupted";
  const note = document.createElement("p");
  note.textContent = paused ? zh ? "可重新启用扩展内核，或查看未完成的卸载。" : "Re-enable Fastctx or review an incomplete removal." : why;
  const retry = document.createElement("button");
  retry.className = "text-button";
  retry.textContent = paused ? zh ? "检查与恢复" : "Review and restore" : zh ? "重新连接" : "Reconnect";
  retry.onclick = () => post({ event: "retry" });
  card.addEventListener("cancel", (event) => event.preventDefault());
  card.append(title, note, retry);
  document.body.append(card);
  card.showModal();
}

export function report(where: Location, loaded = false) {
  if (!ready) return;
  api.setState(where);
  post({ event: loaded ? "loaded" : "route", ...where });
}

export function connect(configure: (next: Preferences) => void): Promise<Hello> {
  api = acquireVsCodeApi();
  return new Promise((resolve) => {
    window.addEventListener("message", ({ data }) => {
      if (!data) return;
      if (data.event === "started" && !ready) {
        const start = data as Hello;
        info = start.info;
        editorVisibility(start.visible !== false);
        document.documentElement.dataset.editorLife = info.window ? "window" : info.service ? "service" : "existing";
        owner = start.epoch;
        ready = true;
        const saved = api.getState();
        resolve(start.route ? start : { ...start, ...saved, route: saved?.route ?? "" });
      } else if (data.event === "failed") failed(data.why, data.paused);
      else if (data.event === "config" && ready) configure(data.config);
      else if (data.event === "wake" && ready) events.dispatchEvent(new Event(data.name));
      else if (data.event === "board" && ready) {
        window.dispatchEvent(new CustomEvent("fastctx-board", { detail: data.value }));
      } else if (!ready || data.epoch !== owner) return;
      else if (data.event === "visibility") editorVisibility(data.visible);
      else if (data.event === "node") {
        info = data.info;
        document.documentElement.dataset.editorLife = info.window ? "window" : info.service ? "service" : "existing";
        window.dispatchEvent(new Event("fastctx-node"));
      } else if (data.event === "navigate" || data.event === "excerpt" || data.event === "first") {
        window.dispatchEvent(new CustomEvent("fastctx-" + data.event, { detail: data }));
      } else if (data.event === "frame") {
        const { kind, id, value } = data.frame;
        if (kind === "push") channels.get(id)?.(value);
        if (kind === "end") channels.delete(id);
      } else if (data.event === "result") {
        const item = pending.get(data.id);
        if (!item) return;
        pending.delete(data.id);
        if (data.ok) item.resolve(data.value);
        else {
          for (const key of item.opened) channels.delete(key);
          item.reject(data.value);
        }
      }
    });
    post({ event: "ready" });
  });
}
