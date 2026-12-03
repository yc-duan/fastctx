// What the interface says of a sealed conversation's archive and of a seal
// (`agent-pause-risk-control`), in each language.

import type { ArchiveShort } from "../world/risk";

export interface RiskWords {
  /** The sheet a holder reads a sealed conversation's archive in. */
  archive: {
    title: string;
    close: string;
    reading: string;
    unreadable: string;
    /** What is shown of it: the turns about the event, and how many turns
     *  were left out before and after. */
    shown(earlier: number, later: number): string;
    /** The archive is still being made: it is read again by itself. */
    making: string;
    /** The event's own record was not found: nothing is shown. */
    notFound: string;
    /** The event's turn exceeded what one reading carries. */
    cut: string;
    /** The archive does not hold every record whole, and why. */
    short(reasons: ArchiveShort[]): string;
  };
  /** The one notice a holder gets as a conversation on their machine is
   *  sealed: a single sentence. */
  notice(conversation: string, machine: string): { title: string; body: string };
}

/** Whether only some of the event's own records were not found. */
const some = (reason: { missing?: number; of?: number }) =>
  (reason.of ?? 0) > 0 && (reason.missing ?? 0) < (reason.of ?? 0);

const zhShort = (reason: ArchiveShort): string => {
  switch (reason.kind) {
    case "making":
      return "留档尚在生成";
    case "deleting":
      return "封存时原件正在删除，留档只含删除后剩下的部分";
    case "link":
      return `${reason.path} 是链接，未跟随`;
    case "no_evidence":
      return some(reason)
        ? `触发记录中有 ${reason.missing} 条（共 ${reason.of} 条）未在复制的记录中找到`
        : "复制的记录中未找到触发记录";
    case "no_login":
      return "未找到这段对话所用的登录";
    case "unread":
      return `${reason.path} 无法读取`;
    case "gone":
      return `会话 ${reason.path} 的记录已不存在`;
    case "no_sessions":
      return "未找到这段对话的会话记录";
    case "not_held":
      return `触发记录所在的 ${reason.path} 不在留档中`;
    case "altered":
      return `${reason.path} 与生成留档时的内容不一致`;
  }
};

const enShort = (reason: ArchiveShort): string => {
  switch (reason.kind) {
    case "making":
      return "it is still being made";
    case "deleting":
      return "its originals were being deleted when it was sealed, so it holds only what remained";
    case "link":
      return `${reason.path} is a link and was not followed`;
    case "no_evidence":
      return some(reason)
        ? `${reason.missing} of the ${reason.of} triggering records were not found in what was copied`
        : "the triggering record was not found in what was copied";
    case "no_login":
      return "the login it worked in was not found";
    case "unread":
      return `${reason.path} could not be read`;
    case "gone":
      return `the record of session ${reason.path} no longer exists`;
    case "no_sessions":
      return "no session records of the conversation were found";
    case "not_held":
      return `${reason.path}, which holds the triggering record, is not in the archive`;
    case "altered":
      return `${reason.path} no longer matches what was archived`;
  }
};

export const zhRisk: RiskWords = {
  archive: {
    title: "留档",
    close: "关闭",
    reading: "正在读取留档",
    unreadable: "无法读取留档",
    shown: (earlier, later) => {
      const left = [earlier ? `之前省略 ${earlier} 轮` : "", later ? `之后省略 ${later} 轮` : ""].filter(Boolean);
      return `显示触发所在的一轮及其前后若干轮${left.length ? `（${left.join("，")}）` : ""}，附件以占位符显示。`;
    },
    making: "留档正在生成，生成后将在此处显示。",
    notFound: "留档中未找到触发记录，因此不显示内容。",
    cut: "触发所在的一轮超出单次读取的上限，仅显示触发记录附近的部分。",
    short: (reasons) => `留档不完整：${reasons.map(zhShort).join("；")}。`,
  },
  notice: (conversation, machine) => ({
    title: "对话已封存",
    body: `${machine} 上的「${conversation}」触发了 Claude 的安全分类器，对话已封存，相关账号在该登录上的使用已暂停。`,
  }),
};

export const enRisk: RiskWords = {
  archive: {
    title: "Archive",
    close: "Close",
    reading: "Reading archive",
    unreadable: "The archive could not be read",
    shown: (earlier, later) => {
      const left = [earlier ? `${earlier} earlier` : "", later ? `${later} later` : ""].filter(Boolean);
      return `Showing the turn that triggered it and the turns around it${left.length ? ` (${left.join(" and ")} turns omitted)` : ""}. Attachments are shown as placeholders.`;
    },
    making: "The archive is being made. It will be shown here once it is ready.",
    notFound: "The triggering record was not found in the archive, so nothing is shown.",
    cut: "The turn that triggered it exceeds what one reading carries; only the part around the triggering record is shown.",
    short: (reasons) => `The archive is incomplete: ${reasons.map(enShort).join("; ")}.`,
  },
  notice: (conversation, machine) => ({
    title: "Conversation sealed",
    body: `"${conversation}" on ${machine} triggered Claude's safety classifier; the conversation is sealed and the related accounts' use of the login is paused.`,
  }),
};
