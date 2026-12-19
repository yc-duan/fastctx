// A late opening still owns the first message. An unknown result also
// leaves open the possibility that the conversation already exists.
export type Opening = "waiting" | "unconfirmed";

export function openingMessage(stage: Opening, english: boolean): string {
  if (stage === "waiting") return english
    ? "Still waiting for the conversation to open. You can leave this page while we check the same request."
    : "新对话还没确认。可以先离开此页，Fastctx 会继续等这次请求的结果。";
  return english
    ? "The conversation may have opened. Check recent conversations before sending the first message again."
    : "还不能确认对话是否已创建。请先查看最近的对话，避免重复发送第一条消息。";
}

export function unconfirmed(error: unknown): error is { unconfirmed: true; message: string } {
  return typeof error === "object" && error !== null && "unconfirmed" in error && error.unconfirmed === true
    && "message" in error && typeof error.message === "string";
}
