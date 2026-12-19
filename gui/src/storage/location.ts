// The drawing and the form read the same checked inputs. A destination
// can change in the drawing without changing any stored file.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { conversation, machine, page, pages, picture } from "../film/picture";
import type { Device } from "../world/storage";
import type { Sheet } from "../app/confirm";
import { deviceMark, deviceStatus, route } from "./diagram";
import type { Context } from "./context";
import { edit, value } from "./editor";
import { searchBox, type Words } from "./shared";

const automatic = picture("stg-automatic", 160, 112, (r) => {
  r.line([43, 56], [80, 56], 3.4, "graphite");
  r.line([80, 26], [80, 85], 3.4, "graphite");
  for (const y of [26, 85]) r.line([80, y], [104, y], 3.4, "graphite");
  r.block(5, 34, 43, 44, "raised", 6);
  r.blot([27, 56], 6, "ink");
  r.block(104, 7, 46, 38, "raised", 6);
  r.block(104, 66, 46, 38, "clay", 6);
  r.check([117, 86], 20, "clay");
});
const distributed = picture("stg-distributed", 160, 112, (r) => {
  for (const x of [8, 86]) {
    r.block(x, 28, 66, 49, "raised", 6);
    r.scribble([17 + x, 50], 36, "ink");
    r.line([x + 23, 83], [x + 43, 83], 3.3, "graphite");
  }
});

function choices(t: Words, devices: Device[], selected: string | null, first: { name: string; sub: string; art: string } | null): string {
  const choice = (id: string, art: string, name: string, sub: string) => `<label${!id ? ' class="stg-suggested"' : ""}>
    <input type="radio" name="computer" value="${escape(id)}" ${(selected ?? "") === id ? "checked" : ""}>
    <span class="stg-pick-row">${art}<span class="stg-pick-name"><span dir="auto" title="${escape(name)}">${escape(name)}</span>
      <small>${escape(sub)}</small></span>${glyph("check", 16)}</span></label>`;
  return `${devices.length > 8 ? searchBox(t("查找电脑", "Find a computer"), "") : ""}<div class="stg-picks scroller">
      ${first ? choice("", first.art, first.name, first.sub) : ""}
      ${devices.map((d) => choice(d.id, deviceMark(d), d.name, deviceStatus(d, t))).join("")}</div>`;
}

function bind(sheet: Sheet, update: (selected: string | null) => void): void {
  const form = sheet.body;
  const save = form.querySelector<HTMLButtonElement>(".sheet-go")!;
  const current = () => form.querySelector<HTMLInputElement>(".stg-picks input:checked");
  const reflect = () => {
    const input = current();
    save.disabled = !input;
    update(input?.value ?? null);
  };
  reflect();
  form.addEventListener("change", reflect);
  const row = current()?.parentElement;
  if (
    row?.parentElement &&
    row.parentElement.scrollHeight > row.parentElement.clientHeight &&
    row.offsetTop + row.offsetHeight > row.parentElement.clientHeight
  )
    row.parentElement.scrollTop = Math.max(0, row.offsetTop - 66);
}

function hint(sheet: Sheet, text: string): void {
  sheet.body.querySelector<HTMLElement>("[data-hint]")!.textContent = text;
}

function endpoint(sheet: Sheet, name: string, image: string): void {
  const label = sheet.body.querySelector<HTMLElement>("[data-destination]")!;
  const art = sheet.body.querySelector<HTMLElement>("[data-shape]")!;
  if (label.textContent === name && art.childElementCount) return;
  label.textContent = name;
  label.title = name;
  art.innerHTML = image;
}

const caption = `<span data-destination dir="auto"></span>`;
const shape = `<span data-shape></span>`;

/** The two computers are the two radio controls. The original moves
 * between their screens; a phone always sends to the selected computer. */
export function whereFiles(ctx: Context): Sheet {
  const { view, t } = ctx;
  const { policy } = view;
  const computers = view.devices.filter((d) => d.computer);
  const defaultDevice = computers.find((d) => d.id === view.default_computer);
  const auto = { name: t("自动选择", "Automatic"), sub: defaultDevice?.name ?? t("暂无可用电脑", "None available"), art: automatic };
  const method = (mode: "sender" | "designated", art: string, name: string) => `<label>
    <input type="radio" name="files" value="${mode}" ${mode === policy.files ? "checked" : ""}>
    <span class="stg-receive"><span class="stg-terminal">${art}</span>
      <span class="stg-method-name">${glyph("check", 15)}${name}</span></span>
  </label>`;
  const sheet = edit(ctx, {
    title: t("文件存放位置", "Where files are stored"),
    style: "stg-location",
    fields: `<fieldset class="stg-field"><legend>${t("从电脑发送时", "When sent from a computer")}</legend>
      <div class="stg-method" data-mode="${policy.files}">
        ${method("sender", machine("laptop"), t("留在发送电脑", "Keep on sender"))}
        ${route}
        ${method("designated", shape, `<span>${t("存到", "Send to")} ${caption}</span>`)}
        <span class="stg-original" aria-hidden="true">${page}</span>
      </div>
    </fieldset>
    <fieldset class="stg-field stg-recipients"><legend><span class="stg-incoming">${machine("phone")}<span data-from></span></span></legend>
      ${choices(t, computers, policy.computer, auto)}
    </fieldset>
    <p class="stg-help" data-hint aria-live="polite"></p>`,
    apply: () =>
      ctx.change((p) => {
        p.files = value(sheet, "files") === "designated" ? "designated" : "sender";
        p.computer = value(sheet, "computer") || null;
      }),
  });
  bind(sheet, (id) => {
    const designated = value(sheet, "files") === "designated";
    const computer = id === "" ? defaultDevice : computers.find((d) => d.id === id);
    const path = sheet.body.querySelector<HTMLElement>(".stg-method")!;
    path.dataset.mode = designated ? "designated" : "sender";
    const from = sheet.body.querySelector<HTMLElement>("[data-from]")!;
    from.textContent = designated ? t("接收手机和电脑文件", "Receive all uploads") : t("接收手机文件", "Receive phone uploads");
    endpoint(sheet, computer?.name ?? t("存储电脑", "storage computer"), deviceMark(computer));
    const location = !computer
      ? id === null
        ? t("原来的电脑已不可用，请重新选择。", "The previous computer is unavailable. Choose another.")
        : t("请先在一台自己的电脑上登录。", "Sign in on one of your computers first.")
      : !computer.online
        ? t(`${computer.name} 离线，传到这里的文件需等它上线后重试。`, `${computer.name} is offline. Retry uploads to it when it returns.`)
        : id === ""
          ? t("自动选择优先使用可直连的在线电脑。", "Automatic prefers an online computer with a direct connection.")
          : t("原件只保存一份。", "Only one original is stored.");
    hint(sheet, location + t("已有原件可在「文件」中移动。", " Move existing originals under Files."));
  });
  return sheet;
}

function passage(art: string, name: string): string {
  return `<div class="stg-passage">
    <span>${art}<span>${escape(name)}</span></span>${route}
    <button type="button" data-focus-destination>${shape}${caption}${glyph("chevron", 13)}</button>
  </div>`;
}

function connect(sheet: Sheet): void {
  sheet.body.querySelector<HTMLElement>("[data-focus-destination]")!.onclick = () => {
    const control =
      sheet.body.querySelector<HTMLElement>("[data-find]") ??
      sheet.body.querySelector<HTMLElement>(".stg-picks input:checked") ??
      sheet.body.querySelector<HTMLElement>(".stg-picks input");
    control?.focus();
    control?.scrollIntoView({ block: "nearest" });
    if (control instanceof HTMLInputElement && control.type === "radio") {
      control.parentElement?.classList.add("stg-locate");
      control.addEventListener("blur", () => control.parentElement?.classList.remove("stg-locate"), { once: true });
    }
  };
}

export function archive(ctx: Context): Sheet {
  const { t, view } = ctx;
  const list = view.devices.filter((d) => d.computer);
  const none = { name: t("不指定", "Not set"), sub: t("各设备自行选择", "Per device"), art: distributed };
  const sheet = edit(ctx, {
    title: t("长期保存对话历史", "Keep all history on one computer"),
    style: "stg-location",
    fields:
      passage(conversation, t("全部可读对话", "All readable chats")) +
      `<fieldset class="stg-field" aria-label="${t("长期保存电脑", "History computer")}">${choices(t, list, view.policy.archive, none)}</fieldset>
       <p class="stg-help" data-hint aria-live="polite"></p>
       <p class="stg-help">${t("仅保存对话历史，不含附件原件和完整命令输出。删除对话或失去权限时，副本也会移除。", "File originals and full command output stay separate. Copies are removed when conversations are deleted or access ends.")}</p>`,
    apply: () => ctx.change((p) => (p.archive = value(sheet, "computer") || null)),
  });
  connect(sheet);
  bind(sheet, (id) => {
    const computer = list.find((d) => d.id === id);
    const name = id === "" ? none.sub : (computer?.name ?? t("请选择电脑", "Choose a computer"));
    endpoint(sheet, name, computer ? deviceMark(computer) : distributed);
    hint(
      sheet,
      !id
        ? id === null
          ? t("原来的电脑已不可用，请重新选择。", "The previous computer is unavailable. Choose another.")
          : t(
              "按各设备自己的范围保存。缩小范围不会删除对话。",
              "Use each device’s history range. Reducing it does not delete conversations."
            )
        : computer?.online
          ? t(
              `${name} 会持续保存全部可读历史，已保存的部分可离线阅读。`,
              `${name} keeps all readable history. Synced pages can be read offline.`
            )
          : t(`${name} 离线，上线后才会继续同步。`, `${name} is offline. Sync will continue when it returns.`)
    );
  });
  return sheet;
}

export function moveTo(ctx: Context, act: (machine: Device) => Promise<void>, count: number, excluded?: string): Sheet {
  const { t, view } = ctx;
  const devices = view.devices.filter((d) => d.online && d.computer && d.id !== excluded);
  const source = view.devices.find((d) => d.id === excluded);
  const sheet = edit(ctx, {
    title: count === 1 ? t("移动原件", "Move original") : t(`移动 ${count} 个文件`, `Move ${count} files`),
    style: "stg-location",
    fields:
      (devices.length ? passage(source ? deviceMark(source) : pages, source?.name ?? t(`${count} 个原件`, `${count} originals`)) : "") +
      `<fieldset class="stg-field" aria-label="${t("移动到", "Move to")}">${choices(t, devices, null, null)}</fieldset>
      <p class="stg-help">${
        devices.length
          ? t(
              "验证完整后才移除旧位置的原件，已有对话仍能打开它。",
              "After verification, the previous original is removed. Conversations keep their links."
            )
          : t("没有其他在线电脑可接收文件。", "No other computer is online to receive these files.")
      }</p>`,
    action: t("移动", "Move"),
    apply: async () => {
      const machine = devices.find((d) => d.id === value(sheet, "computer"));
      if (!machine) throw new Error("choose a computer");
      await act(machine);
    },
  });
  if (devices.length) connect(sheet);
  bind(sheet, (id) => {
    const device = devices.find((d) => d.id === id);
    if (devices.length) endpoint(sheet, device?.name ?? t("选择电脑", "Choose a computer"), device ? deviceMark(device) : automatic);
  });
  return sheet;
}
