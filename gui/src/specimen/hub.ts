// The project page of mark50 with its work under way (`?s=project`): four
// conversations begun there, each with a plan's way, two colleagues, three
// things told that the user has not seen.


/** Each conversation's plan, by `resident@machine`. */
export function specimenHubPlans(): Map<string, string | null> {
  return new Map<string, string | null>([
    [
      "claude-2b1c@laptop",
      "# PID 环改定点\n\n```flow\n读懂溢出 -> 积分放宽到 Q32 -> 整套回归 -> 合进主线 -> 真机验证\n```\n\n- [x] 读懂溢出\n- [x] 积分放宽到 Q32\n- [ ] 整套回归\n- [ ] 合进主线\n- [ ] 真机验证\n",
    ],
    [
      "claude-v01c@laptop",
      "# 夜里的回归与训练\n\n```flow\n整套回归 -> 训练 run3 -> run3b 重跑 -> 定学习率\n```\n\n- [x] 整套回归\n- [x] 训练 run3\n- [ ] run3b 重跑\n- [ ] 定学习率\n",
    ],
    [
      "claude-a7e2@laptop",
      "# 真机验证\n\n```flow\n列清单 -> 借真机 -> 跑 50 次 -> 写报告\n借真机 --> 台架代替: 借不到时\n```\n",
    ],
    ["codex-4c1e@desktop", "# CAN 帧时间戳\n\n```flow\n抓包 -> 驱动层打戳 -> 应用层去重 -> 回放验收\n```\n\n- [x] 抓包\n- [x] 驱动层打戳\n- [x] 应用层去重\n- [ ] 回放验收\n"],
  ]);
}
