// Inline controls for a login's existing grants and common limits.
import { byId, deeds, grantsOf, lines, ME, type Login } from "./data";
import { draw, on, say, state } from "./state";
import { t } from "../labels";

const current = (): Login | undefined => byId.get((state.place as { id: string }).id);

const grantOf = (element: HTMLElement) => {
  const login = current();
  return login ? grantsOf(login).find((grant) => grant.person === element.dataset.person) : undefined;
};

on("edit-grant", (row) => {
  const item = row.closest<HTMLElement>(".lg-item")!;
  const open = !item.classList.contains("open");
  const previous = item.parentElement?.querySelector(".lg-item.open");
  previous?.classList.remove("open");
  previous?.querySelector('[data-act="edit-grant"]')?.setAttribute("aria-expanded", "false");
  row.setAttribute("aria-expanded", String(open));
  item.classList.toggle("open", open);
  state.editing = open ? row.dataset.person! : null;
});
on("grant-limit", (button) => setLimit(button, button.dataset.value === "none" ? null : Number(button.dataset.value)));
/** Sets the share of the person `element` names, the reader's own where
 *  it names them. */
function setLimit(element: HTMLElement, limit: number | null): void {
  const login = current();
  if (!login) return;
  const pending = deeds?.pending?.(login);
  const draft = pending?.kind === "grant" && pending.person === element.dataset.person ? pending : null;
  if (element.dataset.person === ME) {
    const lent = login.lent;
    if (!lent || (draft ?? lent).limit === limit) return;
    if (deeds) void deeds.assist(login, ME, limit, null).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败","Change failed")));
    else {
      lent.limit = limit;
      draw();
    }
    return;
  }
  const grant = grantOf(element);
  if (!grant || (draft ?? grant).limit === limit) return;
  if (deeds) void deeds.assist(login, grant.person, limit, grant.until === null ? null : untilOf(login, grant.person), grant.manages).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败","Change failed")));
  else {
    grant.limit = limit;
    draw();
  }
}
/** Whether a person manages the login with its owner, as its owner says:
 *  one who no longer does is left a share, having had none. */
on("grant-role", (button) => {
  const login = current();
  const grant = grantOf(button);
  const manages = button.dataset.value === "manage";
  if (!login || !grant || !!grant.manages === manages) return;
  const limit = manages ? grant.limit : (grant.limit ?? 25);
  if (deeds) void deeds.assist(login, grant.person, limit, grant.until === null ? null : untilOf(login, grant.person), manages).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败","Change failed")));
  else {
    if (manages) grant.manages = true;
    else delete grant.manages;
    grant.limit = limit;
    draw();
  }
});
/** Whether a person's machines link with the login's machine directly, as
 *  its owner says; where the machine takes no direct connections there is
 *  nothing to say. */
on("grant-direct", (button) => {
  const login = current();
  const grant = grantOf(button);
  const direct = button.dataset.value === "on";
  if (!login || !grant || !login.allowsDirect || (grant.direct !== false) === direct) return;
  if (deeds) void deeds.assist(login, grant.person, grant.limit, grant.until === null ? null : untilOf(login, grant.person), grant.manages, direct).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败","Change failed")));
  else {
    if (direct) delete grant.direct;
    else grant.direct = false;
    draw();
  }
});
// A share typed in its field takes effect as the field is left, or Enter
// is pressed in it; what is not a share from 1 to 100 is put back.
document.addEventListener("change", (event) => {
  const field = (event.target as HTMLElement | null)?.closest?.<HTMLInputElement>("input[data-limit-of]");
  if (!field) return;
  // A whole number, perhaps with its percent sign: `1.5`, `-20` or `1e2`
  // are no share, never read as another number with their marks dropped.
  const text = field.value.trim().replace(/%$/, "").trim();
  const typed = /^\d{1,3}$/.test(text) ? Number(text) : Number.NaN;
  if (!(typed >= 1 && typed <= 100)) {
    field.value = field.defaultValue;
    say(document.documentElement.lang === "en" ? "Enter a whole percent from 1 to 100." : "请输入 1 到 100 的整数");
    return;
  }
  field.dataset.person = field.dataset.limitOf;
  setLimit(field, typed);
});
document.addEventListener("keydown", (event) => {
  const field = (event.target as HTMLElement | null)?.closest?.<HTMLInputElement>("input[data-limit-of]");
  if (field && event.key === "Enter") field.blur();
});
/** When an assistance ends, as the World said it; the specimen keeps none. */
export let untilOf: (login: Login, person: string) => Date | null = () => null;
export function setUntils(how: (login: Login, person: string) => Date | null): void {
  untilOf = how;
}
function setLine(change: (line: { fiveStop: number | null; turns: number | null }) => void): void {
  const login = current();
  if (!login) return;
  const pending = deeds?.pending?.(login);
  const currentLine = pending?.kind === "lines" ? pending.line : lines[login.id] ?? { fiveStop: null, turns: null };
  const line = { ...currentLine };
  change(line);
  if (line.fiveStop === currentLine.fiveStop && line.turns === currentLine.turns) return;
  if (deeds) void deeds.line(login, line).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败","Change failed")));
  else {
    lines[login.id] = line;
    draw();
  }
}
on("line-five", (button) => setLine((line) => (line.fiveStop = button.dataset.value === "none" ? null : Number(button.dataset.value))));
on("line-turns", (button) => setLine((line) => (line.turns = button.dataset.value === "none" ? null : Number(button.dataset.value))));
