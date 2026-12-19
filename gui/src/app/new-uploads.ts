import type { AttachSource } from "../conversation/attach";
import type { Login } from "../world/accounts";
import type { Attachment, UploadTarget } from "../world/attachments";
import { attachStored } from "../world/storage";
import type { NewTalkOptions } from "./new-talk";
import { sameLogin } from "./reach";

interface Route {
  machine: string;
  written: string;
  agent: string;
  home: string | null;
  town: string | null;
  login: Login | null;
}

type Transfers = NonNullable<NewTalkOptions["attach"]>;

/** A set of attachments always goes to one conversation. Only its first
 *  upload allocates the resident. Retries reuse that resident until the
 *  recipient changes. */
export class NewUploads {
  private resident: string | null = null;

  constructor(
    private readonly transfers: Transfers,
    private readonly route: Route,
    private readonly current: () => boolean,
  ) {}

  same(target: Route): boolean {
    const r = this.route;
    return target.machine === r.machine && target.written === r.written && target.agent === r.agent &&
      target.home === r.home && target.town === r.town &&
      (r.login ? !!target.login && sameLogin(r.login, target.login) : !target.login);
  }

  async upload(source: AttachSource, progress: (sent: number) => void): Promise<Attachment> {
    const { login, written, machine, town, agent } = this.route;
    const { words, library, upload } = this.transfers;
    if (!this.current()) throw new Error(words.accountMismatch);
    const target: UploadTarget = this.resident
      ? { kind: "draft", resident: this.resident, town }
      : { kind: "new", agent, town };
    let done: Attachment;
    if (source.kind === "stored") {
      if (!login || !sameLogin(login, source.picked.login)) throw new Error(words.accountMismatch);
      const reply = await attachStored(library, login, source.picked.entry, {
        kind: "attach", home: machine, target, operation: source.operation, composer: null,
      });
      done = reply.attachment;
    } else {
      const place = login ? { account: { hub: login.hub, account: login.account } } : null;
      done = await upload(written, target, source, progress, place);
    }
    if (!this.current()) throw new Error(words.accountMismatch);
    this.resident = done.conversation?.resident ?? done.owner.resident;
    return done;
  }
}
