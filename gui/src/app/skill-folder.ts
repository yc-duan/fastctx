// A skill's folder as a card (`./skill-reader`, `./skill-editor`): its
// files as a tree, and the one chosen under its path. The tree is the one
// a machine's folders are shown as (`../files/tree`), answered here from
// the folder's files: its own first, SKILL.md leading, then its folders, a
// folder that holds nothing but one folder sharing its row with it. A
// small tree stands open whole; a large one opens down to the file shown.
// Where the card has the width, the tree stands beside the file. Where it
// has not, or the page scrolls whole, the card's head opens it: under the
// head on a computer, a sheet from below on a phone. A folder of one file
// has no tree.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { pathOf } from "../files/changed";
import { FileTree, type Listing, type TreeEntry } from "../files/tree";
import type { FilesWords } from "../files/words";
import { SKILL_FILE } from "../world/skills";
import { ActsMenu } from "./acts-menu";

export interface FolderWords {
  /** What the tree holds, said over it on a phone. */
  files: string;
  allFiles(count: number): string;
}

/** How wide the card is before the tree stands beside the file. */
const BESIDE = 600;
/** A tree of no more rows than this stands open whole. */
const OPEN_WHOLE = 12;

let shared: ActsMenu | null = null;
const menuOf = (): ActsMenu => (shared ??= new ActsMenu());

/** A folder of the tree: its files' names, and the folders in it. */
interface Folder {
  files: string[];
  folders: Map<string, Folder>;
}

function foldered(paths: string[]): Folder {
  const top: Folder = { files: [], folders: new Map() };
  for (const path of paths) {
    const parts = path.split("/");
    const name = parts.pop()!;
    let at = top;
    for (const part of parts) {
      let next = at.folders.get(part);
      if (!next) at.folders.set(part, (next = { files: [], folders: new Map() }));
      at = next;
    }
    at.files.push(name);
  }
  return top;
}

/** A folder's rows: its files, SKILL.md first, then its folders, each
 *  named with the folders it alone leads through. */
function rowsOf(folder: Folder): { files: string[]; folders: [string, Folder][] } {
  const files = [...folder.files].sort((a, b) => Number(b === SKILL_FILE) - Number(a === SKILL_FILE) || a.localeCompare(b));
  const folders = [...folder.folders]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, held]): [string, Folder] => {
      let label = name;
      let at = held;
      while (at.files.length === 0 && at.folders.size === 1) {
        const [next, inner] = at.folders.entries().next().value!;
        label = `${label}/${next}`;
        at = inner;
      }
      return [label, at];
    });
  return { files, folders };
}

/** How many rows `folder` has opened whole; the paths of its folders, as
 *  their rows name them, are added to `into`. */
function measured(folder: Folder, under: string, into: string[]): number {
  const { files, folders } = rowsOf(folder);
  let rows = files.length + folders.length;
  for (const [label, held] of folders) {
    into.push(`${under}${label}`);
    rows += measured(held, `${under}${label}/`, into);
  }
  return rows;
}

export class FolderCard {
  readonly element = document.createElement("div");
  /** Where the file shown is drawn. */
  readonly body = document.createElement("div");
  /** At the head's end: what one who writes the folder does to its files. */
  readonly acts = document.createElement("span");
  private readonly side = document.createElement("div");
  private readonly head = document.createElement("div");
  private readonly where = document.createElement("span");
  private readonly all = document.createElement("button");
  /** The tree of the folder shown: one to a folder, so what was opened in
   *  one is not opened in the next. */
  private tree: FileTree;
  /** What the folder is called: its files' paths in the tree begin with it. */
  private root = "";
  private paths: string[] = [];
  private chosen = "";
  private top: Folder = { files: [], folders: new Map() };
  /** Where the tree stands: nowhere, beside the file, or over it once the
   *  head is pressed. */
  private stands: "none" | "beside" | "over" = "none";
  private readonly watch = new ResizeObserver(() => this.lay());

  constructor(
    private readonly words: FolderWords,
    private readonly fileWords: FilesWords,
    private readonly choose: (path: string) => void,
  ) {
    this.element.className = "skd";
    this.element.dataset.tree = "none";
    this.side.className = "skd-tree";
    const main = document.createElement("div");
    main.className = "skd-main";
    const { head } = this;
    head.className = "skd-head";
    this.where.className = "skd-where";
    this.all.className = "skd-all";
    this.all.type = "button";
    this.all.hidden = true;
    this.all.setAttribute("aria-haspopup", "tree");
    this.all.setAttribute("aria-expanded", "false");
    this.acts.className = "skd-acts";
    this.body.className = "skd-body";
    head.append(this.where, this.all, this.acts);
    main.append(head, this.body);
    this.element.append(this.side, main);
    this.tree = this.planted();
    this.all.addEventListener("click", () => menuOf().openWith(this.all, this.words.files, this.tree.element));
    this.watch.observe(this.element);
  }

  private planted(): FileTree {
    const tree = new FileTree({
      words: this.fileWords,
      list: (path) => Promise.resolve(this.listing(path)),
      chosen: (path) => {
        shared?.close();
        this.choose(path.slice(this.root.length + 1));
        this.toTop();
      },
      detail: String,
    });
    tree.element.classList.add("skd-files");
    return tree;
  }

  /** Shows the folder called `root`, of the files `paths`, the one at
   *  `chosen` opened. */
  show(root: string, paths: string[], chosen: string): void {
    const moved = root !== this.root;
    const changed = moved || paths.length !== this.paths.length || paths.some((path, at) => path !== this.paths[at]);
    if (changed) {
      this.root = root;
      this.paths = [...paths];
      this.top = foldered(paths);
      this.all.innerHTML = `${escape(this.words.allFiles(paths.length))}${glyph("chevron", 12)}`;
    }
    if (moved) {
      shared?.close();
      this.tree.leave();
      this.tree = this.planted();
      if (this.stands === "beside") this.side.replaceChildren(this.tree.element);
      this.tree.show(root, "all");
      const folders: string[] = [];
      if (measured(this.top, `${root}/`, folders) <= OPEN_WHOLE) this.tree.expand(folders);
    } else if (changed) this.tree.reread();
    if (changed || chosen !== this.chosen) {
      this.chosen = chosen;
      this.tree.select(chosen ? `${root}/${chosen}` : null);
      const cut = chosen.lastIndexOf("/") + 1;
      this.where.innerHTML = pathOf({ path: chosen, folder: chosen.slice(0, cut), name: chosen.slice(cut) });
    }
    if (changed) this.lay();
  }

  /** Where the page was read down past the card's top, its head holding in
   *  sight, the file now chosen is brought back to its first line. */
  private toTop(): void {
    const past = this.head.getBoundingClientRect().top - this.element.getBoundingClientRect().top;
    if (past < 1) return;
    for (let at = this.element.parentElement; at; at = at.parentElement) {
      if (at.scrollHeight <= at.clientHeight + 1 || !/(auto|scroll)/.test(getComputedStyle(at).overflowY)) continue;
      at.scrollTop -= past;
      return;
    }
  }

  /** What the folder at `path` of the tree holds. */
  private listing(path: string): Listing {
    const within = path === this.root ? "" : path.slice(this.root.length + 1);
    let folder: Folder | undefined = this.top;
    for (const part of within ? within.split("/") : []) folder = folder?.folders.get(part);
    const under = within ? `${this.root}/${within}/` : `${this.root}/`;
    const { files, folders } = folder ? rowsOf(folder) : { files: [], folders: [] };
    const entries: TreeEntry[] = [
      ...files.map((name): TreeEntry => ({ name, path: `${under}${name}`, kind: "file" })),
      ...folders.map(([label]): TreeEntry => ({ name: label, path: `${under}${label}`, kind: "folder" })),
    ];
    return { path, parent: null, entries };
  }

  /** Where the tree stands, by the card's width and whether its page
   *  scrolls whole (`skills-page`: one pane at a time). */
  private lay(): void {
    const width = this.element.clientWidth;
    if (!width) return;
    const whole = this.element.closest("[data-panes]")?.getAttribute("data-panes") === "one";
    const stands = this.paths.length < 2 ? "none" : width >= BESIDE && !whole ? "beside" : "over";
    if (stands === this.stands) return;
    this.stands = stands;
    this.element.dataset.tree = stands;
    this.all.hidden = stands !== "over";
    shared?.close();
    if (stands === "beside") this.side.replaceChildren(this.tree.element);
  }
}
