// Interactive browser specimens, never used by an installed app.
import type { HubAccounts } from "../world/accounts";
import type { DataReply, Temporary } from "../world/data";
import type { Options } from "../storage/context";
import type { Conversation, Device, FileEntry, StorageAnswer, StorageView } from "../world/storage";
import { asAttachment } from "../world/storage";

const MiB = 1024 * 1024;
const hour = 3600000;
const titles = [
  "雨后，城南的第二条街",
  "制作电吉他的试听片段",
  "把旧相簿按拍摄月份整理",
  "工作室的预约页面",
  "把三月的采访整理成稿",
  "展厅平面图与指示牌",
  "徒步路线，周末两天一夜",
  "分别导出浅色与深色的图标",
  "优化录屏剪辑的音画同步",
  "写一封简短的回信",
  "为远方的朋友做一本小画册",
  "Reading notes · Chapter IV",
];
const names = [
  ["工作室漫游.mp4", "video/mp4", 3258],
  ["街角速写.png", "image/png", 4.25],
  ["吉他试听 · take 03.wav", "audio/wav", 42.8],
  ["春季展览手册.pdf", "application/pdf", 18.62],
  ["IMG_0721.jpg", "image/jpeg", 3.7],
  ["排练室混音.mp3", "audio/mpeg", 9.1],
  ["采访笔记.md", "text/markdown", 0.058],
  ["一周的片段.mov", "video/quicktime", 655.7],
  ["报价表.xlsx", "application/vnd.ms-excel", 0.14],
  ["The architecture of memory, working notes from a walk through the old town.docx", "application/msword", 1.51],
] as const;

type Sample = Pick<Options, "ask" | "cache" | "save" | "open" | "forget" | "retention">;
const samples = new Map<string, Sample>();
export function sampleStorage(params: URLSearchParams, hubs: () => HubAccounts[]): Sample {
  const session = (network?: string | null, account?: string | null): Sample => {
    const hub = hubs().find((h) => h.hub === network || h.name === network) ?? hubs()[0];
    const name = account ?? hub?.logins[0] ?? "me";
    const scope = JSON.stringify([hub?.hub, name]);
    let current = samples.get(scope);
    if (!current) {
      current = storageFor(params, hub, name);
      samples.set(scope, current);
    }
    return current;
  };
  return {
    ...session(),
    ask: (call) => ("account" in call ? session(call.hub, call.account).ask(call) : session().ask(call)),
  };
}

function storageFor(params: URLSearchParams, hub: HubAccounts | undefined, account: string): Sample {
  const network = hub?.hub ?? "";
  const phone = params.has("phone");
  const many = params.has("many");
  const empty = params.has("empty");
  const machines = ["desktop", "laptop", "phone", "studio", "server"];
  if (many) for (let n = 0; n < 100; n++) machines.push(`field-${n + 1}`);
  const devices: Device[] = machines
    .map((name, i) => ({
      name,
      id: name,
      here: name === (phone ? "phone" : "desktop"),
      online: i !== 3,
      computer: name !== "phone",
      direct: i === 0 || i === 4,
    }))
    .sort((a, b) => Number(b.here) - Number(a.here));
  const view: StorageView = {
    hub: hub?.name ?? "home",
    network,
    account,
    devices,
    version: 9,
    default_computer: "desktop",
    supported: !params.has("legacy"),
    policy: {
      files: "sender",
      computer: "desktop",
      archive: "server",
      history: { mode: "on_demand" },
      devices: { phone: { mode: "recent", days: 7 }, desktop: { mode: "recent", days: 30 } },
      pinned: { desktop: ["codex-7f3a"] },
      cache_days: 30,
      cache_mib: 4096,
    },
  };
  const stamp = Date.now();
  const history: Conversation[] = Array.from({ length: empty ? 0 : many ? 357 : 24 }, (_, n) => {
    const agent = ["codex", "claude", "antigravity"][n % 3]!;
    const resident = n === 0 ? "codex-7f3a" : `${agent}-${(10000 + n).toString(16)}`;
    const machine = ["laptop", "desktop", "studio", "server"][n % 4]!;
    const local = machine === (phone ? "phone" : "desktop");
    const readable = n % 6 !== 3;
    return {
      key: resident,
      resident,
      machine,
      agent,
      title: titles[n % titles.length]! + (n < titles.length ? "" : ` · ${n + 1}`),
      project: n % 3 ? "城南" : null,
      archived: n % 11 === 10,
      active_ms: stamp - (n === 0 ? 0.4 : n * n * 3) * hour,
      local,
      readable,
      bytes: readable ? Math.round((n + 2) * 0.7 * MiB) : 0,
      cached: !local && readable && n > 7 ? { scope: `copy-${n}`, holding: 2 } : null,
    };
  });
  const files: FileEntry[] = Array.from({ length: empty ? 0 : many ? 264 : names.length }, (_, i) => {
    const [name, media_type, size] = names[i % names.length]!;
    const location = ["desktop", "desktop", "laptop", "studio"][i % 4]!;
    const talk = history[i]!;
    const first = { conversation: { resident: talk.resident, machine: talk.machine }, attachment: `attachment-${i}` };
    const file = { name: i < names.length ? name : `${i + 1} – ${name}`, media_type, size: Math.ceil(size * MiB), sha256: "73".repeat(32) };
    return {
      version: i + 42,
      file: {
        original: { account: { hub: network, account }, opened: stamp - 90 * hour, id: `file-${i}` },
        file,
        name: location,
        computer: location,
        created: new Date(stamp - (i * i + i + 1) * hour).toISOString(),
        kept: i % 3 === 1,
        received: i % 2 === 0 ? "direct" : "local",
        first,
        uses: i === 7 ? [] : [first],
      },
    };
  });
  let cache = 230 * MiB;
  let days = 7;
  let guest = 14;
  const rooms: Temporary[] = history.slice(1, 8).map((talk, i) => ({
    key: { room: talk.resident, stamp: String(i) },
    title: talk.title,
    guest: i === 3,
    bytes: [264, 121, 93, 52, 24, 19, 1][i]! * MiB,
    changed: new Date(talk.active_ms).toISOString(),
    busy: i === 2,
  }));
  const sample: Sample = {
    async ask(call) {
      await new Promise<void>((resolve) => setTimeout(resolve, params.has("slow") ? 1500 : 80));
      if (params.has("broken") && call.do === "storage") throw new Error("the hub is not online");
      const tell = (answer: StorageAnswer): DataReply => ({ data: "storage", answer: structuredClone(answer) });
      switch (call.do) {
        case "storage": {
          const request = call.request;
          if (request.action === "settings") return tell({ result: "settings", view });
          if (request.action === "save") {
            if (request.expected !== view.version) throw new Error("storage preferences changed elsewhere");
            view.version = (view.version ?? 0) + 1;
            view.policy = structuredClone(request.policy);
            return tell({ result: "settings", view });
          }
          if (request.action === "file")
            return tell({ result: "changed", entry: files.find((e) => e.file.original.id === request.id) ?? null });
          if (request.action === "files") {
            const at = Number(request.after),
              entries = files.slice(at, at + 100);
            return tell({
              result: "files",
              page: { entries, after: at + entries.length < files.length ? String(at + entries.length) : null },
            });
          }
          const ref = request.action === "transfer" ? request.transfer : request;
          const index = files.findIndex((e) => e.file.original.id === ref.id);
          const entry = files[index];
          if (!entry || entry.version !== ref.expected) throw new Error("the file changed elsewhere");
          entry.version++;
          if (request.action === "keep") entry.file.kept = request.kept;
          if (request.action === "delete" || (!entry.file.kept && !entry.file.uses.length)) {
            files.splice(index, 1);
            return tell({ result: "changed", entry: null });
          }
          if (request.action === "transfer") {
            const { computer, change } = request.transfer;
            if (change.kind === "move") entry.file.name = entry.file.computer = computer;
            else {
              const resident = change.target.kind === "new" ? "codex-preview" : change.target.resident;
              const attachment = asAttachment(entry.file);
              attachment.id = `attachment-preview-${entry.version}`;
              attachment.conversation = { machine: change.home, resident };
              entry.file.uses.push({ conversation: attachment.conversation, attachment: attachment.id });
              return tell({ result: "attached", attachment, composer: null });
            }
          }
          return tell({ result: "changed", entry });
        }
        case "histories": {
          const at = Number(call.after);
          return {
            data: "histories",
            page: { entries: structuredClone(history.slice(at, at + 64)), after: at + 64 < history.length ? String(at + 64) : null },
          };
        }
        case "clear_copies": {
          const chosen = history.filter((h) => h.cached && (!call.only || call.only.some((k) => k.scope === h.cached?.scope)));
          const keys = chosen.map((h) => h.cached!);
          const bytes = chosen.reduce((sum, h) => sum + h.bytes, 0);
          if (call.apply)
            for (const h of chosen) {
              h.bytes = 0;
              h.readable = false;
              h.cached = null;
            }
          return { data: "cleared", applied: call.apply, scopes: chosen.length, keys, bytes, kept: [] };
        }
        case "clear_scratch": {
          const results = call.rooms.map(({ room }) => {
            const index = rooms.findIndex((r) => r.key.room === room);
            const item = index >= 0 ? rooms.splice(index, 1)[0] : undefined;
            return { name: room, outcome: { outcome: "deleted" as const, bytes: item?.bytes ?? 0 } };
          });
          return { data: "scratch_cleared", results };
        }
        case "guest_days":
          guest = call.days;
          return { data: "guest_days", days: guest };
        case "output_days":
          if (call.days) days = call.days;
          return { data: "output_days", days };
        case "list": {
          const originals = phone ? 0 : files.filter((e) => e.file.name === "desktop").reduce((n, e) => n + e.file.file.size, 0);
          const scratch = phone ? 0 : rooms.reduce((n, r) => n + r.bytes, 0);
          const library = 1782 * MiB;
          const kinds = phone
            ? { conversations: library, host_records: 0, command_output: 0, cache, program: 0, other: 43 * MiB }
            : {
                conversations: originals + library + 166 * MiB,
                host_records: 953 * MiB,
                command_output: 352 * MiB + scratch,
                cache,
                program: 221 * MiB,
                other: 43 * MiB,
              };
          return {
            data: "listed",
            root_bytes: Object.values(kinds).reduce((a, b) => a + b, 0) - kinds.host_records,
            machine: phone ? "phone" : "desktop",
            at: new Date().toISOString(),
            root: "C:/Users/me/.fastctx",
            output_days: days,
            kinds,
            local: {
              available: 183 * 1024 * MiB,
              originals,
              library,
              scratch,
              ...(phone ? {} : { guest_days: guest }),
              rooms: phone ? [] : structuredClone(rooms),
              issues: [],
            },
            conversations: history
              .filter((h) => h.local)
              .map((h) => ({
                name: h.resident,
                title: h.title,
                group: h.archived ? "removed" : "listed",
                agent: h.agent,
                bytes: h.bytes,
                parts: { records: h.bytes, command_output: 0, host: { kept: "none" } },
                last_activity: new Date(h.active_ms).toISOString(),
              })),
          };
        }
        default:
          throw new Error("unknown storage operation");
      }
    },
    cache: {
      size: async () => cache,
      clear: async () => {
        cache = 0;
      },
    },
    open: async () => {},
    save: async () => true,
    forget: async (resident) => {
      const n = history.findIndex((h) => h.resident === resident);
      if (n >= 0) history.splice(n, 1);
      return "deleted";
    },
    retention: async (_machine, ask) => ({
      owner: true,
      rule: ask.do === "owner" && ask.own_days ? { own_days: ask.own_days } : {},
      conversations: history.map((h) => ({ resident: h.resident, idle_since: new Date(h.active_ms).toISOString() })),
    }),
  };
  return sample;
}
