// A late opening still owns the first message. An unknown result also
// leaves open the possibility that the conversation already exists.
export type Opening = "waiting" | "unconfirmed";

export function openingMessage(stage: Opening, english: boolean): string {
  if (stage === "waiting") return english
    ? "Waiting for the chat to open. You can leave this page."
    : "正在等待新对话打开。离开此页后仍会继续等待。";
  return english
    ? "The chat may have opened. Check recent chats before resending."
    : "新对话可能已创建。重发前请先查看最近的对话。";
}

export function unconfirmed(error: unknown): error is { unconfirmed: true; message: string } {
  return typeof error === "object" && error !== null && "unconfirmed" in error && error.unconfirmed === true
    && "message" in error && typeof error.message === "string";
}
