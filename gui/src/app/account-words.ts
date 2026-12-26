// What the pages about accounts say (`world-gui.md`, 账号、机器、共享与协助):
// logging in; the machines a login may use, the agents assisting it, and what
// is set on them; the account itself, with its level, its devices, who came
// into it, the machines whose agents may reach its machines, the one-time
// tokens that let another device in, its password and its projects; and the
// super administrator's page of the hub. In the user's words
// (`world-gui.md`, 用词).

import { wholeDollars } from "../world/money";
import type { Strain } from "../world/world";
import type { DirectWords } from "./direct-why";
import type { MachineFindWords } from "./machine-find";
import type { GroupWords } from "./machine-groups";
import type { PasswordProblem } from "./password";
import { enProblems, failure, zhProblems, type ProblemWords } from "./problem";
import type { MachineLogAction } from "../world/machine-log";
import type { Unfit } from "../world/accounts";
import type { NetworkWords } from "../film/network";
import { agentName } from "../world/names";
import { enNameSaid, zhNameSaid, type NameSaid } from "./name-words";
import type { WhenWords } from "./when";
import { enMoment, enWhen, zhMoment, zhWhen, type MomentWords } from "./when-words";

export interface LoginWords {
  lede: string;
  newNetwork: string;
  phoneTitle: string;
  scanHelp: string;
  title: string;
  /** The two ways in for a computer in no World yet. */
  join: string;
  joinWhat: string;
  create: string;
  createWhat: string;
  /** Making a World on a server over SSH (`remote-world.ts`). */
  remote: string;
  remoteWhat: string;
  server: string;
  sshPort: string;
  sshUser: string;
  signInBy: string;
  keyFile: string;
  keyPassword: string;
  keyMissing: string;
  /** The button that opens the system's file picker for the key. */
  chooseKey: string;
  /** After a field's label, for one that may be left empty. */
  optional: string;
  /** The bar a new password must clear, said before it is typed. */
  passwordFloor: string;
  next: string;
  firstTime: string;
  fingerprintWhat: string;
  trust: string;
  fingerprintChanged: string;
  sudoPassword: string;
  sudoWanted: string;
  proxy: string;
  proxyWhat: string;
  portClosed(port: string): string;
  /** What the server said, in the person's words. */
  sshRefused: string;
  sshUnreachable: string;
  sudoWrong: string;
  notLinux: string;
  /** The server's architecture is neither x86_64 nor aarch64. */
  notArch: string;
  /** Adding a server to an existing World over SSH. */
  addGo: string;
  adding: string;
  remoteSteps: Record<"connect" | "check" | "bring" | "upload" | "hub" | "login" | "join" | "arrive" | "withdraw", string>;
  /** The four steps of making a World on a server, over its form. */
  remoteStages: [string, string, string, string];
  /** On the button while signing in to the server to look at it. */
  looking: string;
  /** Where other devices will reach the network made. */
  networkAt(address: string): string;
  portTaken: string;
  portRange: string;
  /** Under the administrator's fields: who it is, or, for a World the
   *  server keeps already, that it is the one it was made with. */
  adminWhat: string;
  adminAgain: string;
  /** The name this computer takes in the World made. */
  hereName: string;
  sameNames: string;
  /** A server that keeps a World already: by its name, or one left half
   *  made; finishing it, signing in to it, taking it down. */
  found(world: string): string;
  foundHalf: string;
  resumeGo: string;
  signInThere: string;
  withdrawGo: string;
  withdrawTitle(world: string | null): string;
  withdrawWhat: string;
  withdrawType(world: string): string;
  withdrawConfirm: string;
  withdrawing: string;
  /** Where only a line run on the server takes it down. */
  withdrawByHand: string;
  /** After a step that failed: again, or back to what was asked. */
  retry: string;
  backToEdit: string;
  /** In what is being made: the network, its administrator, the server and
   *  this computer. */
  thisComputer: string;
  hub: string;
  account: string;
  password: string;
  passwordAgain: string;
  passwordsDiffer: string;
  passwordRule: Record<PasswordProblem, string>;
  /** How strong a password that passes is, from enough to strong. */
  strength: [string, string, string];
  name: string;
  phoneName: string;
  /** What is wrong with a machine or server name as typed. */
  nameSaid: NameSaid;
  /** `said` about the field labelled `field`, where a form has two names. */
  inField(field: string, said: string): string;
  go: string;
  going: string;
  signUp: string;
  signUpGo: string;
  /** On a phone: read the code a computer shows with the camera. */
  scan: string;
  withPassword: string;
  /** A computer joins with an account and its password, or by a code
   *  (`world-network.md`, 受管机器): the two tabs, the code's field, and the
   *  card of what it lets this computer into before it is used. */
  byPassword: string;
  byCode: string;
  code: string;
  peeking: string;
  codeOwner: string;
  codeNetwork: string;
  managedTitle: string;
  managedCan(account: string): string;
  managedNot: string;
  codeAs(account: string): string;
  codeUnknown: string;
  codeGo: string;
  /** Why this Fastctx cannot become a managed machine, and the way out. */
  fresh: string;
  unfit: Record<Unfit["why"], string>;
  removeFirst: string;
  scanFailed: string;
  alone: string;
  aloneWhat: string;
  /** What the hub is, in one line under the ways in. */
  hubIs: string;
  /** Under the title of making a World: what it asks of the machine the
   *  hub goes on. */
  createHub: string;
  remoteHub: string;
  /** The name a server takes in the World: its host name to begin with,
   *  read from it once signed in. */
  serverName: string;
  serverNameReading: string;
  /** Creating a World with this computer as its hub. */
  worldName: string;
  admin: string;
  reach: string;
  reachWhat: string;
  extra: string;
  extraHint: string;
  port: string;
  /** An address on a TUN, VPN or virtual switch. */
  virtual: string;
  noAddresses: string;
  noReach: string;
  resumeAddress(addresses: string): string;
  resumeAdmin: string;
  resumeService: string;
  existingNetwork(name: string): string;
  createGo: string;
  createAsks: string;
  creating: string;
  joined(hub: string): string;
  created(world: string): string;
  kept: Record<"declined" | "unsupported", string>;
  keepGo: string;
  keptCommand: string;
  addDevice: string;
  enter: string;
  back: string;
  /** The logins this computer or device has already. */
  already(logins: string): string;
  /** Between the items of a list. */
  separator: string;
  placeMissing: string;
  place: string;
  problems: ProblemWords;
}

export const zhPasswordRule: Record<PasswordProblem, string> = { short: "至少 8 位", "one-kind": "需包含字母、数字、符号中的两种", name: "不能包含账号名", common: "这个密码太常见" };

export const enPasswordRule: Record<PasswordProblem, string> = { short: "At least 8 characters", "one-kind": "Use two of letters, digits and symbols", name: "Cannot contain the account name", common: "This password is too common" };
// The bar a new password must clear, and how strong one is, wherever one is set.
export const zhPasswordFloor = "至少 8 位，字母、数字、符号中至少两种";
export const enPasswordFloor = "At least 8 characters, with two of letters, numbers and symbols";
export const zhStrength: [string, string, string] = ["强度一般", "强度较高", "强度高"];
export const enStrength: [string, string, string] = ["Fair", "Good", "Strong"];

export const zhLogin: LoginWords = {
  lede: "连接你的设备",
  newNetwork: "新建网络",
  phoneTitle: "用手机接着工作",
  scanHelp: "在电脑上打开「机器」页，点「添加设备」后选「手机」生成二维码。",
  title: "登录",
  join: "加入网络",
  joinWhat: "使用账号或入网码",
  create: "在本机创建",
  createWhat: "这台电脑需保持开机",
  remote: "在服务器上创建",
  remoteWhat: "用 SSH 连接 Linux 主机",
  hubIs: "中枢管理设备的访问权限，转发设备之间的消息。",
  createHub: "这台电脑将作为中枢，睡眠或关机时其他设备无法连接。",
  remoteHub: "这台服务器将作为中枢，停机时其他设备无法连接。",
  server: "服务器地址",
  sshPort: "SSH 端口",
  sshUser: "用户名",
  signInBy: "登录方式",
  keyFile: "私钥文件",
  keyPassword: "私钥密码",
  keyMissing: "请选择私钥文件",
  chooseKey: "选择文件",
  optional: "（可选）",
  passwordFloor: zhPasswordFloor,
  next: "下一步",
  firstTime: "首次连接该服务器",
  fingerprintWhat: "服务器的指纹",
  trust: "信任并继续",
  fingerprintChanged: "服务器指纹与本机记录不一致，未连接",
  sudoPassword: "sudo 密码",
  sudoWanted: "需要 sudo 密码",
  proxy: "代理",
  proxyWhat: "服务器须经 HTTP 代理访问外网时填写，例如 http://127.0.0.1:7890；此后经该代理连接中枢服务器",
  portClosed: (port) => `无法连接端口 ${port}，请在防火墙或安全组中放行`,
  sshRefused: "服务器拒绝了该用户名、密码或私钥",
  sshUnreachable: "无法连接该服务器的 SSH 端口",
  sudoWrong: "sudo 密码错误",
  notLinux: "该服务器不是 Linux",
  notArch: "该服务器的架构不受支持，仅支持 x86_64 与 aarch64",
  addGo: "添加",
  adding: "正在添加…",
  remoteSteps: { connect: "连接服务器", check: "检查服务器", bring: "下载服务器程序", upload: "上传程序", hub: "创建网络", login: "本机登录", join: "服务器加入", arrive: "迁移中枢服务器", withdraw: "撤销网络" },
  remoteStages: ["服务器", "网络", "管理员", "机器"],
  looking: "正在连接…",
  networkAt: (address) => `其他设备经 ${address} 连接`,
  portTaken: "服务器上该端口已被占用",
  portRange: "端口须在 1 到 65535 之间",
  adminWhat: "网络中唯一的超级管理员，本机以此登录",
  adminAgain: "使用创建网络时的管理员账号登录",
  hereName: "本机名称",
  sameNames: "两台机器不能同名",
  found: (world) => `该服务器上已有网络「${world}」`,
  foundHalf: "该服务器上有一个未完成的网络",
  resumeGo: "继续完成",
  signInThere: "用管理员登录",
  withdrawGo: "撤销并重建",
  withdrawTitle: (world) => (world ? `撤销网络「${world}」` : "撤销未完成的网络"),
  withdrawWhat: "将完整移除服务器上的 Fastctx，包括该网络及其账号与记录；已连接的设备将无法再连接。",
  withdrawType: (world) => `输入「${world}」确认`,
  withdrawConfirm: "撤销",
  withdrawing: "正在撤销…",
  withdrawByHand: "该服务器的 sudo 需要密码，请在其终端中运行：",
  retry: "重试",
  backToEdit: "返回修改",
  thisComputer: "本机",
  hub: "中枢服务器地址",
  account: "账号",
  password: "密码",
  passwordAgain: "确认密码",
  passwordsDiffer: "两次输入的密码不一致",
  passwordRule: zhPasswordRule,
  strength: zhStrength,
  name: "电脑名称",
  phoneName: "手机名称",
  nameSaid: zhNameSaid,
  // The field takes the place of 名称 in the sentence: 电脑名称不能包含空格.
  inField: (field, said) => (said.includes("名称") ? said.replace("名称", field) : `${field}：${said}`),
  go: "登录",
  going: "正在登录…",
  signUp: "注册账号",
  signUpGo: "注册并登录",
  scan: "扫码登录",
  withPassword: "使用账号密码登录",
  byPassword: "账号密码",
  byCode: "入网码",
  code: "入网码",
  peeking: "正在查看…",
  codeOwner: "主人",
  codeNetwork: "网络",
  managedTitle: "本机将成为受管机器",
  managedCan: (account) => `${account} 的智能体可在此系统账户中运行命令、读写文件`,
  managedNot: "本机自身不可使用：无工作台，也不能管理网络与账号",
  codeAs: (account) => `以 ${account} 登录`,
  codeUnknown: "使用此入网码加入",
  codeGo: "加入",
  fresh: "受管机器须为全新安装的 Fastctx。",
  unfit: {
    network: "本机已属于其他网络。",
    conversations: "本机的 Fastctx 已有对话记录。",
    integrated: "本机的智能体已接入 Fastctx。",
    unknown: "无法确定本机的智能体是否已接入 Fastctx。",
  },
  removeFirst: "先彻底移除",
  scanFailed: "无法扫描",
  alone: "暂不加入",
  aloneWhat: "本机可单独使用，之后可随时加入或新建网络",
  worldName: "网络名称",
  serverName: "服务器名称",
  serverNameReading: "正在读取主机名…",
  admin: "管理员账号",
  reach: "连接地址",
  reachWhat: "其他电脑经这些地址连接本机",
  extra: "其他地址",
  extraHint: "例如公网 IP",
  port: "端口",
  virtual: "虚拟",
  noAddresses: "未找到网络地址，请手动填写",
  noReach: "请至少选择或填写一个地址",
  resumeAddress: (addresses) => `网络已保存。请用原地址 ${addresses} 和原管理员密码继续。`,
  resumeAdmin: "网络已保存，请使用创建时的管理员账号和密码。",
  resumeService: "网络已保存。请再次提交并允许安装中枢服务，管理员密码不变。",
  existingNetwork: (name) => `本机已是「${name}」的中枢，请用该网络的名称继续。`,
  createGo: "新建",
  createAsks: "需要管理员权限",
  creating: "正在新建…",
  joined: (hub) => `已加入 ${hub}`,
  created: (world) => `${world} 已建好`,
  kept: { declined: "开机自启未设置", unsupported: "此系统不支持开机自启" },
  keepGo: "设置",
  keptCommand: "开机自启需在终端运行",
  addDevice: "添加设备",
  enter: "进入",
  back: "返回",
  already: (logins) => `已登录：${logins}`,
  separator: "、",
  placeMissing: "Fastctx 组件未安装",
  place: "安装",
  problems: zhProblems,
};

export const enLogin: LoginWords = {
  lede: "Connect your devices",
  newNetwork: "Create a network",
  phoneTitle: "Link your phone",
  scanHelp: "On your computer, go to Machines → Add device → Phone to get a QR code.",
  title: "Log in",
  join: "Join a network",
  joinWhat: "Use an account or an invitation code",
  create: "Host on this computer",
  createWhat: "Keep this computer on to host the network.",
  remote: "Host on a server",
  remoteWhat: "Use an always-on Linux server over SSH.",
  hubIs: "The hub manages access and carries messages between devices.",
  createHub: "Keep this computer on. Other devices cannot connect while it is asleep or shut down.",
  remoteHub: "Keep this server running so other devices can connect.",
  server: "Server address",
  sshPort: "SSH port",
  sshUser: "User",
  signInBy: "Sign in with",
  keyFile: "Private key file",
  keyPassword: "Key passphrase",
  keyMissing: "Choose a private key file",
  chooseKey: "Choose a file",
  optional: " (optional)",
  passwordFloor: enPasswordFloor,
  next: "Next",
  firstTime: "First time on this server",
  fingerprintWhat: "The server's fingerprint",
  trust: "Trust and go on",
  fingerprintChanged: "This server's fingerprint differs from the one this computer recorded; not connected",
  sudoPassword: "sudo password",
  sudoWanted: "sudo needs a password",
  proxy: "Proxy",
  proxyWhat: "Where the server reaches the internet through an HTTP proxy, as http://127.0.0.1:7890; it reaches the hub through it from then on",
  portClosed: (port) => `Port ${port} cannot be reached; allow it in the firewall or security group`,
  sshRefused: "The server did not accept this user and password or key",
  sshUnreachable: "Cannot reach this server's SSH port",
  sudoWrong: "Wrong sudo password",
  notLinux: "This server is not Linux",
  notArch: "This server's architecture is not supported; only x86_64 and aarch64 are",
  addGo: "Add",
  adding: "Adding…",
  remoteSteps: { connect: "Connect", check: "Look at the server", bring: "Download the program for the server", upload: "Upload the program", hub: "Set up the network", login: "Sign this computer in", join: "Add the server", arrive: "Move the hub there", withdraw: "Take the network down" },
  remoteStages: ["Server", "Network", "Administrator", "Machines"],
  looking: "Connecting…",
  networkAt: (address) => `Other devices connect at ${address}`,
  portTaken: "This port is already in use on the server",
  portRange: "The port is a number from 1 to 65535",
  adminWhat: "The network's one super administrator; this computer signs in with it",
  adminAgain: "Sign in with the administrator account the network was made with",
  hereName: "This computer's name",
  sameNames: "The two machines need different names",
  found: (world) => `This server already holds the network “${world}”`,
  foundHalf: "This server holds a network that was never finished",
  resumeGo: "Finish it",
  signInThere: "Sign in as its administrator",
  withdrawGo: "Take it down and start over",
  withdrawTitle: (world) => (world ? `Take down “${world}”` : "Take down the unfinished network"),
  withdrawWhat: "Fastctx goes from the server entirely: the network, its accounts and records go, and devices connected to it cannot connect again.",
  withdrawType: (world) => `Type “${world}” to confirm`,
  withdrawConfirm: "Take down",
  withdrawing: "Taking it down…",
  withdrawByHand: "This server's sudo wants a password; run this in its terminal:",
  retry: "Try again",
  backToEdit: "Back to edit",
  thisComputer: "This computer",
  hub: "Hub address",
  account: "Account",
  password: "Password",
  passwordAgain: "Confirm password",
  passwordsDiffer: "Passwords don't match",
  passwordRule: enPasswordRule,
  strength: enStrength,
  name: "Computer name",
  phoneName: "Phone name",
  nameSaid: enNameSaid,
  inField: (field, said) => `${field}: ${said}`,
  go: "Log in",
  going: "Logging in…",
  signUp: "Sign up",
  signUpGo: "Sign up and log in",
  scan: "Scan to log in",
  withPassword: "Use account and password",
  byPassword: "Password",
  byCode: "Code",
  code: "Code",
  peeking: "Checking…",
  codeOwner: "Owner",
  codeNetwork: "Network",
  managedTitle: "This computer becomes a managed machine",
  managedCan: (account) => `Agents on ${account}'s side run commands and read and write files in this system account`,
  managedNot: "This computer uses nothing itself: no workbench, no managing networks or accounts",
  codeAs: (account) => `Log in as ${account}`,
  codeUnknown: "Join with this code",
  codeGo: "Join",
  fresh: "A managed machine starts from a Fastctx never used. ",
  unfit: {
    network: "This computer is on another network.",
    conversations: "This Fastctx has had conversations.",
    integrated: "Agents on this computer have Fastctx in them.",
    unknown: "Whether agents on this computer have Fastctx in them is not known.",
  },
  removeFirst: "Remove everything first",
  scanFailed: "Could not scan",
  alone: "Not now",
  aloneWhat: "Use this computer on its own and join or create a network any time",
  worldName: "Network name",
  serverName: "Server name",
  serverNameReading: "Reading its host name…",
  admin: "Administrator account",
  reach: "Connection addresses",
  reachWhat: "Other computers connect to this one at these addresses",
  extra: "Other address",
  extraHint: "e.g. a public IP",
  port: "Port",
  virtual: "virtual",
  noAddresses: "No network address found. Enter one",
  noReach: "Choose or enter at least one address",
  resumeAddress: (addresses) => `Network saved. Use the original address (${addresses}) and administrator password.`,
  resumeAdmin: "Network saved. Use the existing administrator account and password.",
  resumeService: "Network saved. Submit again and allow the hub service to be installed. The administrator password stays the same.",
  existingNetwork: (name) => `This computer hosts “${name}”. Use that network name to continue.`,
  createGo: "Create",
  createAsks: "Requires administrator rights",
  creating: "Creating…",
  joined: (hub) => `Joined ${hub}`,
  created: (world) => `${world} is ready`,
  kept: { declined: "Start at boot is not set up", unsupported: "This system does not support start at boot" },
  keepGo: "Set up",
  keptCommand: "To start at boot, run in a terminal",
  addDevice: "Add a device",
  enter: "Enter",
  back: "Back",
  already: (logins) => `Logged in: ${logins}`,
  separator: ", ",
  placeMissing: "Fastctx components are not installed",
  place: "Install",
  problems: enProblems,
};

/** Ending an assistance, which deletes what was born under it, asked once
 *  and not undone (the user, 2026-11-20: 「「结束协助」直接删数据，同时去掉撤销，
 *  改成弹确认框」). */
export interface EndAssistWords {
  endAssistTitle(to: string): string;
  endAssistWhat(to: string): string;
  endAssistGo: string;
  endedAssist(to: string): string;
  /** The assistance's grants are not at hand: it is not ended unbound. */
  endAssistStale: string;
}

const zhEndAssist: EndAssistWords = {
  endAssistTitle: (to) => `结束对 ${to} 的协助`,
  endAssistWhat: (to) =>
    `结束后 ${to} 不能再用这个登录。${to} 借这个登录开过的会话，会从这台机器和中枢上删除，无法撤销。派生代理会话和共享会话会保留，并列出来供你处理。`,
  endAssistGo: "结束并删除",
  endedAssist: (to) => `已结束对 ${to} 的协助，${to} 的会话正在删除`,
  endAssistStale: "这里看不到这份协助的凭据，请刷新后再结束",
};

const enEndAssist: EndAssistWords = {
  endAssistTitle: (to) => `Stop assisting ${to}`,
  endAssistWhat: (to) =>
    `${to} will no longer use this login. The conversations ${to} opened with it are deleted from this machine and the hub; this cannot be undone. Delegated agent conversations, and ones shared with others, are kept and listed for you.`,
  endAssistGo: "Stop and delete",
  endedAssist: (to) => `Stopped assisting ${to}; their conversations are being deleted`,
  endAssistStale: "This assistance's grant is not shown here; refresh, then end it",
};

export interface MachinesWords extends EndAssistWords {
  title: string;
  /** The head's button that lets another machine or device in. */
  add: string;
  here: string;
  /** What the hub's super administrator may do, said behind a pointer's
   *  rest on a member's hub; the short of it, on the page. */
  superNote(admin: string): string;
  superShort(admin: string): string;
  online(since: string): string;
  onlineNow: string;
  /** Its Fastctx held up or stuck, as its hub hears it (`world-engine.md`,
   *  量与告警), and what that means, for the pointer's rest. */
  strain: Record<Strain, string>;
  strainWhy: Record<Strain, string>;
  offline(since: string | null): string;
  unknown: string;
  factsUnknown(why: string): string;
  /** The names a machine had, each still naming it. */
  formerly(names: string[]): string;
  /** A hub on the map, by how this computer reaches it; pointed at, its
   *  title and how many machines are registered on it. */
  hubOnline: string;
  hubConnecting: string;
  /** Since when the line to a hub is down, and why as the kernel said it. */
  hubDownSince(at: string, why: string | null): string;
  hubOff: string;
  /** What the hub is, in one line in its details. */
  hubIs: string;
  hubTitle(name: string): string;
  hubMachines(n: number): string;
  /** The account's level on a hub, and what it does there. */
  levelSuper: string;
  levelMember: string;
  inviteDevice: string;
  manageHub: string;
  /** How this computer reaches a hub. */
  linkOnline(address: string): string;
  linkVia(through: string, address: string): string;
  linkConnecting(error: string | null): string;
  linkStopped(reason: string): string;
  linkDissolved: string;
  /** Where this computer stands on a hub. */
  registeredUnder(account: string): string;
  onlyLogins(accounts: string): string;
  via(through: string): string;
  /** Under a machine's name on the drawing, when it reaches the hub
   *  through another. */
  viaShort(through: string): string;
  yours: string;
  ownedBy(account: string): string;
  /** Another's machine shared with this account; a member's, used as the
   *  super administrator: the tag, and the saying behind it. */
  sharedInShort(owner: string): string;
  superInShort(owner: string): string;
  sharedIn(owner: string): string;
  superIn(owner: string): string;
  /** Whom this account shared its machine with, and whom a login of it
   *  assists, each ended with a press. */
  sharedTo: string;
  /** A share given but not yet in force: the machine clears first. */
  shareWaits(machine: string): string;
  assisting: string;
  takeBack(to: string): string;
  /** Gives back the share of another's machine this account holds. */
  leave: string;
  leaveTitle(machine: string): string;
  leaveWhat(owner: string): string;
  endAssist(to: string): string;
  separator: string;
  /** A machine of another whose agents may reach this account's machines. */
  reaching: string;
  reachingWhat: string;
  jobs(n: number): string;
  home: string;
  hosts: string;
  asking: string;
  notAsked(why: string): string;
  notInstalled: string;
  loggedIn: string;
  loggedOut: string;
  loginUnknown: string;
  toolsIn: string;
  toolsOut: string;
  toolsOld: string;
  putIn: string;
  takeOut: string;
  renew: string;
  applied: string;
  notApplied(why: string): string;
  /** Whether Claude here may work without asking for approval. */
  unattendedYes: string;
  unattendedNo: string;
  allow: string;
  withdraw: string;
  /** A login of an agent the World did not find, added by its directory;
   *  one it found, no longer listed. */
  addHome: string;
  addHomeWhere(agent: "codex" | "claude"): string;
  addHomeGo: string;
  cancel: string;
  homeAdded(dir: string): string;
  hideHome: string;
  hideHomeWhat: string;
  homeHidden(name: string): string;
  homeNotChanged(why: string): string;
  share: string;
  assist: string;
  remove: string;
  /** An agent of another's assisting the account, on a machine of theirs:
   *  the tag on the map, the one line on its panel, and the saying behind
   *  both. */
  assistShort(owner: string): string;
  /** A machine of another's whose agents assist the account, as the map and
   *  the list name it: whose agents, never the machine. */
  assistAgents(owner: string): string;
  assistantNote: string;
  assistantSaid(owner: string): string;
  /** An assisting login its machine does not list. */
  assistantGone: string;
  talk: string;
  /** On its own, in no network: the film of what a network is for, and the
   *  two ways into one. */
  film: NetworkWords;
  /** In a network: the film again, over the drawing, and closing it. */
  filmAgain: string;
  filmAgainWhat: string;
  filmClose: string;
  newNetwork: string;
  joinNetwork: string;
  /** The drawing as a canvas: what it is to a screen reader, its corner
   *  controls, the dashed ring that adds a machine and what it says while
   *  one is on its way, and what floats beside one chosen. */
  map: string;
  zoomOut: string;
  zoomIn: string;
  fit: string;
  scale: string;
  addMachine: string;
  waitingJoin: string;
  details: string;
  closeDetails: string;
  actions: string;
  /** The bar beside the one chosen: its "⋯", letting it go on a phone,
   *  and the names of the facts on the card of a hub or a phone. */
  moreActs: string;
  closeSpot: string;
  spot: { copy: string; address: string; link: string; machines: string; admin: string; signedIn: string; state: string };
  /** A share or an assistance ended from the drawing, and giving it
   *  again. */
  tookBack(to: string): string;
  undo: string;
  confirm: string;
  more: string;
  /** On a machine others may connect to directly, for a pointer resting on
   *  its ring. */
  takesDirect: string;
  /** The groups round a hub, written along their arcs: the account's own
   *  machines, and those whose agent assists from another. Others' are
   *  named by `ownedBy`. */
  mineGroup: string;
  assistGroup(owner: string): string;
  /** What is done with the groups of machines (`world-network.md`, 机器的分组). */
  groups: GroupWords;
  /** Under a group's name on the drawing: how many, how many online. */
  groupSub(count: number, online: number): string;
  /** How many online, as it follows `groupCount` in `groupSub`: for a row
   *  that may keep only how many. */
  groupOnline(online: number): string;
  /** On a box seen from afar, after its name: how many; its bar says how
   *  many are online. */
  groupCount(count: number): string;
  /** The list's sections past the account's own: the machines shared with
   *  it, the members' its administrator sees, and those whose agents
   *  assist it. */
  sharedSection: string;
  membersSection: string;
  assistSection: string;
  /** The page's two ways of showing the machines, and what the choice is. */
  viewMap: string;
  viewList: string;
  views: string;
  /** Finding machines by name, by whose they are or by group, and the list
   *  when none matches. */
  find: MachineFindWords;
  noneFound: string;
  /** On the list: the hub's row, a line's round trip, how many agents are
   *  at work on a machine, and a read-only device with what it is. */
  listHub: string;
  listMs(ms: number): string;
  busy(n: number): string;
  /** A managed machine (`world-network.md`, 受管机器): its tag, and what it
   *  is behind a pointer's rest. */
  managed: string;
  managedWhat: string;
  /** A phone signed in to the account, beside the machines: under its
   *  name, behind a pointer's rest, since when, and taking it out. */
  phone: string;
  phoneWhat: string;
  phoneSince(at: string): string;
  removePhone: string;
  removePhoneWhat(name: string): string;
  /** A visitor's machine, as the network's administrator sees it: under its
   *  name, and behind a pointer's rest. */
  visitorMachine: string;
  visitorWhat: string;
  /** After the name of a visitor's group of machines. */
  visitor: string;
  /** A machine's direct links, in its details: one up, how fast or that
   *  it is; one down, that it is and why; where others reach it. */
  directMs(ms: number): string;
  directUp: string;
  directDown: string;
  directAt(addresses: string): string;
  directWhy: DirectWords;
  /** Under the drawing, for a mouse: how to zoom and how to move it. */
  hintZoom: string;
  hintPan: string;
  /** Several machines framed with the mouse, and what is done to them
   *  together. */
  framedTitle(n: number): string;
  framedShare: string;
  framedRemove: string;
  framedClear: string;
  framedShareTitle(n: number): string;
  framedRemoveTitle(n: number): string;
  framedRemoveWhat(names: string[]): string;
  /** Letting other machines connect to one directly, and no longer: the
   *  administrator's, from beside its ring. */
  allowDirect: string;
  stopDirect: string;
  directTitle(machine: string): string;
  directAddresses: string;
  directSeen: string;
  directCard: string;
  directPort: string;
  directPickOne: string;
  directPortWrong: string;
  directWhat: string;
  directGo: string;
  directChecking: string;
  directAllowed(machine: string): string;
  stopDirectTitle(machine: string): string;
  stopDirectSaid: string;
  directStopped(machine: string): string;
  relay: string;
  relayTitle(machine: string): string;
  relayAddresses: string;
  relayWhat: string;
  relayGo: string;
  relayStopped(machine: string): string;
  /** Dissolving the network: the super administrator's, from beside the
   *  server on the drawing; `away`, its machines and phones offline now
   *  (`world-network.md`, 解散网络). */
  dissolve: string;
  dissolveTitle(hub: string): string;
  dissolveWhat(hub: string, away: number): string;
  dissolveGo: string;
  /** Sealing every asset at each start of the server, and opening them:
   *  the super administrator's, from beside the server (design §17 (b)). */
  assetSeal: string;
  assetSealTitle(sealing: boolean): string;
  assetSealWhat(sealing: boolean): string;
  assetSealGo(sealing: boolean): string;
  openAssets: string;
  openAssetsTitle: string;
  openAssetsWhat(why: string): string;
  openAssetsGo: string;
  /** The server's background sync limit: the super administrator's, from
   *  beside the server (`hub-pace-sheet.ts`). */
  pace: string;
  paceState(rate: number | null): string;
  paceOn: string;
  paceOnSaid: string;
  paceRate: string;
  paceUnit: string;
  paceRange(least: number, most: number): string;
  paceFailed(why: string): string;
  paceClose: string;
  paceDone: string;
  /** Said once on each computer or phone that was on networks dissolved. */
  dissolvedTitle(hubs: string[]): string;
  dissolvedWhat(phone: boolean, many: boolean): string;
  dissolvedSeen: string;
  /** Moving the server to another machine: the administrator's, from beside
   *  the server on the drawing (`world-gui.md`, 把中枢服务器搬到别处). */
  moveHub: string;
  moveChoose: string;
  moveNewServer: string;
  /** Why a machine cannot take the server, from what the server says. */
  moveWhyNot: { offline: string; hosts: string; moving(to: string): string; older: string; system: string; notOwn: string; other: string };
  moveSleeps: string;
  moveTitle(to: string): string;
  /** What goes with the server, as a row of tags. */
  moveCarries: string[];
  moveSaid: string;
  moveWhat: string;
  /** Over the field the network's name is typed into, to move or dissolve it. */
  typeName(hub: string): string;
  moveGo: string;
  moveNewTitle: string;
  moveNext: string;
  moveStages: Record<"preparing" | "service" | "reaching" | "copying" | "switching" | "following" | "done" | "cancelled", string>;
  moveTo(to: string): string;
  moveMoved(to: string): string;
  moveInstallHere: string;
  moveInstall: string;
  moveInstallThere(machine: string): string;
  /** The command that installs the server there, on its system. */
  moveInstallCommand(os: string): string;
  moveCopy: string;
  moveCopied: string;
  moveCall: string;
  moveRetry: string;
  moveFollowing(machines: number, devices: number): string;
  moveAllFollowed: string;
  moveOldForwards: string;
  moveOldStopped: string;
  moveOldDeleted: string;
  moveStop: string;
  moveStopTitle: string;
  moveStopSaid(machines: string[]): string;
  moveDelete: string;
  moveDeleteTitle: string;
  moveDeleteSaid: string;
  /** The hub's record of changes, in the drawing's corner. */
  log: string;
  logEmpty: string;
  logEarlier: string;
  logFailed: string;
  /** Who asked: an account, and the device it asked from. */
  logBy(account: string | null, device: string | null): string;
  /** A request the hub could not tie to the account it named. */
  logUnverified: string;
  /** What a record changed, in a line; `null` for what is not about
   *  machines (accounts, passwords, projects). */
  logSaid(action: MachineLogAction): string | null;
}

export const zhMachines: MachinesWords = {
  ...zhEndAssist,
  title: "机器",
  add: "添加",
  here: "本机",
  superNote: (admin) => `管理员 ${admin} 可访问你的所有机器`,
  superShort: (admin) => `管理员 ${admin}`,
  online: (since) => `${since} 起在线`,
  onlineNow: "在线",
  strain: { busy: "很忙", stuck: "卡住" },
  strainWhy: { busy: "繁忙：近一分钟内，任务排队等待超过 1 秒", stuck: "卡住：有任务超过 30 秒无进展" },
  offline: (since) => (since ? `${since} 起离线` : "离线"),
  unknown: "状态未知",
  factsUnknown: () => "无法获取状态",
  formerly: (names) => `曾用名 ${names.join("、")}`,
  hubOnline: "已连接",
  hubConnecting: "连接中",
  hubDownSince: (at, why) => (why ? `${at} 起断开：${why}` : `${at} 起断开`),
  hubOff: "未连接",
  hubIs: "认出网络里的每台设备，管着谁能用哪台机器，机器之间的话经它转达",
  hubTitle: (name) => `中枢服务器 ${name}`,
  hubMachines: (n) => `${n} 台机器`,
  levelSuper: "管理员",
  levelMember: "成员",
  inviteDevice: "添加设备",
  manageHub: "管理账号",
  linkOnline: (address) => `已连上 ${address}`,
  linkVia: (through, address) => `经 ${through} 连上 ${address}`,
  linkConnecting: () => "连接中",
  linkStopped: () => "已被中枢服务器移除",
  linkDissolved: "网络已解散",
  registeredUnder: (account) => `${account} 的机器`,
  onlyLogins: (accounts) => `已登录 ${accounts}`,
  via: (through) => `经 ${through} 连着中枢服务器`,
  viaShort: (through) => `经 ${through}`,
  yours: "你的",
  ownedBy: (account) => `${account} 的`,
  sharedInShort: (owner) => `${owner} 共享`,
  superInShort: (owner) => `成员 ${owner} 的`,
  sharedIn: (owner) => `${owner} 共享给你：与 ${owner} 共同管理，可使用其上所有智能体；你的操作对 ${owner} 可见`,
  superIn: (owner) => `成员 ${owner} 的机器，管理员可使用；你的操作对 ${owner} 可见`,
  sharedTo: "共享给",
  shareWaits: (machine) => `待 ${machine} 上线并清除对方无权查看的内容后生效`,
  assisting: "协助",
  takeBack: (to) => `收回 ${to}`,
  leave: "不再使用",
  leaveTitle: (machine) => `不再用 ${machine}？`,
  leaveWhat: (owner) => `此机器将不再共享给你；如需使用，请 ${owner} 重新共享`,
  endAssist: (to) => `结束对 ${to} 的协助`,
  separator: "、",
  reaching: "可访问你的机器",
  reachingWhat: "你使用过此机器上的智能体，因此它们可访问你的机器；可在账号页撤销",
  jobs: (n) => `${n} 个作业`,
  home: "家目录",
  hosts: "智能体",
  asking: "检测中…",
  notAsked: () => "无法获取智能体",
  notInstalled: "未安装",
  loggedIn: "已登录",
  loggedOut: "未登录",
  loginUnknown: "登录状态未知",
  toolsIn: "已接入 fastctx",
  toolsOut: "未接入 fastctx",
  toolsOld: "fastctx 版本过旧",
  putIn: "接入",
  takeOut: "移除",
  renew: "更新",
  applied: "已完成",
  notApplied: failure(zhProblems, "操作失败"),
  unattendedYes: "已授权自动运行",
  unattendedNo: "未授权自动运行",
  allow: "授权",
  withdraw: "撤销",
  addHome: "添加登录",
  addHomeWhere: (agent) => (agent === "codex" ? "CODEX_HOME 目录" : "CLAUDE_CONFIG_DIR 目录"),
  addHomeGo: "添加",
  cancel: "取消",
  homeAdded: (dir) => `已添加 ${dir}`,
  hideHome: "隐藏",
  hideHomeWhat: "不再列出和使用这个登录；重新添加其目录即可恢复",
  homeHidden: (name) => `已隐藏 ${name}`,
  homeNotChanged: failure(zhProblems, "操作失败"),
  share: "共享",
  assist: "协助",
  remove: "移除",
  assistShort: (owner) => `来自 ${owner}`,
  assistAgents: (owner) => `${owner} 的智能体`,
  assistantNote: "在你的机器上工作",
  assistantSaid: (owner) => `${owner} 的智能体在协助你`,
  assistantGone: "该登录已不可用",
  talk: "新对话",
  film: {
    captions: ["智能体在本机上工作", "多台机器连接同一台中枢服务器，即组成一个网络", "智能体可在任一台机器上工作：写下 on gpu，任务即在该机器运行", "合上电脑，任务照常完成，结果随时可取", "文件在机器之间直接传输，机器也可共享给他人"],
    thought: "Thought for 2s",
    ran: "运行",
    hub: "中枢服务器",
    shared: "共享给 bo",
  },
  filmAgain: "重播",
  filmAgainWhat: "网络能做什么",
  filmClose: "关闭",
  newNetwork: "新建网络",
  joinNetwork: "加入网络",
  map: "机器图：按住滚轮拖动，Ctrl 加滚轮缩放，Tab 逐台选中",
  zoomOut: "缩小",
  zoomIn: "放大",
  fit: "看全",
  scale: "比例",
  addMachine: "添加机器",
  waitingJoin: "等待加入",
  details: "详情",
  closeDetails: "收起详情",
  actions: "操作",
  moreActs: "更多",
  closeSpot: "取消选择",
  spot: { copy: "复制地址", address: "地址", link: "连接", machines: "机器", admin: "管理员", signedIn: "登录", state: "状态" },
  tookBack: (to) => `已收回 ${to}`,
  undo: "撤回",
  confirm: "确定",
  more: "细节",
  takesDirect: "其他机器可直连此机器",
  mineGroup: "我的",
  assistGroup: (owner) => `来自 ${owner}`,
  groups: {
    group: "分组",
    groupTitle: (machine) => `把 ${machine} 放进分组`,
    groupMany: (count) => `把这 ${count} 台放进分组`,
    noGroup: "不分组",
    newGroup: "新建分组",
    groupName: "组名",
    groupGo: "确定",
    cancel: "取消",
    more: (group) => `${group}：更多`,
    renameGroup: "改组名",
    renameGroupTitle: (group) => `给「${group}」改个名字`,
    endGroup: "解散分组",
    movedOne: (machine, group) => (group ? `${machine} 已移入「${group}」` : `${machine} 已移出分组`),
    movedMany: (count, group) => (group ? `${count} 台已移入「${group}」` : `${count} 台已移出分组`),
    renamedGroup: (from, to) => `「${from}」已改名为「${to}」`,
    endedGroup: (group) => `「${group}」已解散`,
    groupNameLong: "组名最多 32 个字",
    groupNameEmpty: "请输入组名",
  },
  groupSub: (count, online) => `${count} 台　${online} 在线`,
  groupOnline: (online) => `　${online} 在线`,
  groupCount: (count) => `${count} 台`,
  sharedSection: "共享给我的",
  membersSection: "其他成员的",
  assistSection: "协助我的",
  viewMap: "图",
  viewList: "列表",
  views: "显示方式",
  find: {
    find: "查找机器",
    placeholder: "机器、人或分组…",
    found: (total) => `${total} 台`,
    count: (current, total) => `${current} / ${total}`,
    none: "无结果",
    previous: "上一个",
    next: "下一个",
    close: "关闭查找",
  },
  noneFound: "无匹配的机器",
  listHub: "中枢服务器",
  listMs: (ms) => `${ms} ms`,
  busy: (n) => `${n} 个智能体在进行`,
  managed: "受管",
  managedWhat: "受管机器：不登录任何账号，供你的智能体工作",
  phone: "手机",
  phoneWhat: "手机仅登录此账号，不运行智能体",
  phoneSince: (at) => `${at} 登录`,
  removePhone: "移除",
  removePhoneWhat: (name) => `${name} 将退出此账号。`,
  visitorMachine: "访客的机器",
  visitorWhat: "访客的机器仅归访客本人：可查看是否在线，但无法使用",
  visitor: "访客",
  directMs: (ms) => `${ms} ms`,
  directUp: "已连上",
  directDown: "未连上",
  directAt: (addresses) => `本机直连地址 ${addresses}`,
  directWhy: {
    silent: (seconds) => `连上后 ${seconds} 秒没有回应`,
    silentShort: "连上后没有回应",
    unreachable: (seconds) => `${seconds} 秒内连不上`,
    unreachableShort: "连不上",
    refused: "对方拒绝连接",
    failed: "连接失败",
    noAddress: "不知道它的地址",
    cut: "连接被切断",
    quiet: (seconds) => `${seconds} 秒没有收到消息`,
    quietShort: "没有消息",
    closed: "对方关闭了连接",
    card: (name) => `经网卡「${name}」`,
    system: "经系统路由",
    proxy: (at) => `经代理 ${at}`,
    here: "在本机",
    attempt: (address, route, outcome) => `${address}（${route}）：${outcome}`,
  },
  hintZoom: "缩放",
  hintPan: "按住拖动",
  framedTitle: (n) => `已选 ${n} 台`,
  framedShare: "共享",
  framedRemove: "移除",
  framedClear: "取消选择",
  framedShareTitle: (n) => `共享这 ${n} 台`,
  framedRemoveTitle: (n) => `移除这 ${n} 台？`,
  framedRemoveWhat: (names) => `${names.join("、")} 将断开中枢服务器并退出所有账号，共享与协助随之失效，本网络同步过去的数据将被清除。`,
  allowDirect: "允许直连",
  stopDirect: "停止直连",
  directTitle: (machine) => `允许直接连到 ${machine}`,
  directAddresses: "其他机器的连接地址",
  directSeen: "中枢服务器看到的",
  directCard: "网卡",
  directPort: "端口",
  directPickOne: "请至少选择一个地址",
  directPortWrong: "端口须为 1 到 65535 之间的数",
  directWhat: "其他机器与此机器直接通信，不经中枢服务器；无法连接中枢的机器也可经此中转。开启时中枢将从外部试连一次，请在防火墙、安全组或路由器中放行该端口。",
  directGo: "允许",
  directChecking: "中枢服务器正在测试连接",
  directAllowed: (machine) => `已允许直接连到 ${machine}`,
  stopDirectTitle: (machine) => `不再允许直接连到 ${machine}？`,
  stopDirectSaid: "与其他机器的通信改经中枢服务器转发。",
  directStopped: (machine) => `已不再允许直接连到 ${machine}`,
  relay: "为局域网内的机器连接中枢",
  relayTitle: (machine) => `允许 ${machine} 为局域网内的机器连接中枢`,
  relayAddresses: "局域网内机器的连接地址",
  relayWhat: "局域网内无法连接中枢服务器的机器经此机器连接，加入网络时亦可。仅转发加密连接，不读取内容；此机器运行时，这些机器才在线。",
  relayGo: "开启",
  relayStopped: (machine) => `${machine} 已不再替局域网里的机器连中枢`,
  dissolve: "解散网络",
  dissolveTitle: (hub) => `解散 ${hub}？`,
  dissolveWhat: (hub, away) =>
    `所有机器与手机将离开 ${hub}，入网码作废，此后无法再加入，不可撤回。${away ? `当前离线的 ${away} 台将在下次上线时离开。` : ""}各电脑上的 Fastctx 保留，本网络同步的数据一并清除。`,
  dissolveGo: "解散",
  assetSeal: "启动时封存资产",
  assetSealTitle: (sealing) => (sealing ? "启动时封存资产？" : "启动时不再封存资产？"),
  assetSealWhat: (sealing) =>
    sealing
      ? "中枢服务器每次启动后，所有机器暂时无法读取或同步资产（对话时间线等），须在此确认后放开。用于防止整机镜像恢复后、核对之前有人按旧授权读取资产；代价是每次重启都需确认一次。下次启动生效。"
      : "中枢服务器启动后直接放开资产，不再等待确认。下次启动生效。",
  assetSealGo: (sealing) => (sealing ? "开启" : "关闭"),
  openAssets: "放开资产",
  openAssetsTitle: "放开中枢服务器的资产？",
  openAssetsWhat: (why) => `资产已封存：${why}。请确认账号、共享与项目无误后再放开。`,
  openAssetsGo: "放开",
  pace: "后台同步限速",
  paceState: (rate) => (rate ? `后台同步限速：每秒 ${megabytes(rate)} MB` : "后台同步限速：不限"),
  paceOn: "限速",
  paceOnSaid: "机器之间的后台同步经中枢服务器转发时，合计每秒不超过下面的流量；查看对话与页面不受限制。不限速时，中枢服务器按排队情况自行调节。",
  paceRate: "每秒至多",
  paceUnit: "MB",
  paceRange: (least, most) => `请填写 ${least} 到 ${most} 之间的数`,
  paceFailed: (why) => `未能保存：${why}`,
  paceClose: "关闭",
  paceDone: "完成",
  dissolvedTitle: (hubs) => `${hubs.join("、")} 已解散`,
  dissolvedWhat: (phone, many) => `管理员已解散${many ? "这些网络" : "该网络"}，本${phone ? "手机" : "电脑"}已离开。Fastctx 保留，${many ? "这些网络" : "该网络"}同步到本机的数据已清除。`,
  dissolvedSeen: "确定",
  moveHub: "迁移到…",
  moveChoose: "选一台接手中枢服务器",
  moveNewServer: "一台新服务器",
  moveWhyNot: {
    offline: "离线",
    hosts: "中枢服务器位于此机器",
    moving: (to) => `正在迁移到 ${to}`,
    older: "该机器的 Fastctx 版本过旧",
    system: "中枢服务器只能装在 Windows 和 Linux 上",
    notOwn: "只有管理员自己的机器能接手",
    other: "不能接手",
  },
  moveSleeps: "该机器会睡眠，睡眠时整个网络无法连接中枢服务器",
  moveTitle: (to) => `将中枢服务器迁移到 ${to}？`,
  moveCarries: ["账号", "机器", "权限", "项目", "信"],
  moveSaid: "无需重新登录。",
  moveWhat: "迁移中枢服务器的整个目录，身份不变。复制期间照常服务，仅切换时短暂暂停；之后旧位置将连入的机器转至新位置，直至全部完成迁移。旧数据停用但不删除，可在中枢服务器详情中删除。",
  typeName: (hub) => `输入网络名称 ${hub} 确认`,
  moveGo: "迁移",
  moveNewTitle: "将中枢服务器迁移到新服务器",
  moveNext: "下一步",
  moveStages: { preparing: "准备", service: "安装中枢服务器", reaching: "连接新位置", copying: "复制记录", switching: "切换", following: "等待各机器迁移", done: "完成", cancelled: "已取消" },
  moveTo: (to) => `正在迁移到 ${to}`,
  moveMoved: (to) => `已迁移到 ${to}`,
  moveInstallHere: "本机将安装中枢服务器，需管理员确认一次。",
  moveInstall: "安装",
  moveInstallThere: (machine) => `在 ${machine} 的 Fastctx 中点击「安装」，或在其终端中运行：`,
  moveInstallCommand: (os) => (os === "windows" ? "fastctx hub arrive" : "sudo fastctx hub arrive"),
  moveCopy: "复制",
  moveCopied: "已复制",
  moveCall: "取消迁移",
  moveRetry: "重试",
  moveFollowing: (machines, devices) => [machines ? `${machines} 台机器` : "", devices ? `${devices} 台设备` : ""].filter(Boolean).join("、") + "尚未迁移",
  moveAllFollowed: "均已迁移",
  moveOldForwards: "旧位置转发中",
  moveOldStopped: "旧位置已停止，数据停用未删除",
  moveOldDeleted: "旧数据已删除",
  moveStop: "停止旧位置的转发",
  moveStopTitle: "停止旧位置的转发？",
  moveStopSaid: (machines) => `${machines.length ? `${machines.join("、")} 尚未迁移，` : ""}停止后须在这些机器上重新登录，登录后仍为同一台机器。`,
  moveDelete: "删除旧数据",
  moveDeleteTitle: "删除旧位置的数据？",
  moveDeleteSaid: "删除后无法回退到旧位置。",
  log: "变更记录",
  logEmpty: "暂无记录",
  logEarlier: "更早",
  logFailed: "读取失败",
  logBy: (account, device) => [account, device].filter(Boolean).join("　"),
  logUnverified: "未验证",
  logSaid: (a) => {
    switch (a.change) {
      case "share":
        return a.shared ? `把 ${a.machine} 共享给 ${a.to}` : `收回 ${a.machine} 对 ${a.to} 的共享`;
      // Assistance, under the names the hub first wrote it under.
      case "lend":
        if (!a.lent) return `结束 ${a.machine} 上的 ${agentName(a.agent)} 对 ${a.to} 的协助`;
        return `安排 ${a.machine} 上的 ${agentName(a.agent)} 协助 ${a.to}${a.until ? `，到 ${zhMoment.stamp(new Date(a.until))}` : ""}${a.daily ? `，每天 约 ${wholeDollars(a.daily / 1_000_000)}` : ""}${a.weekly ? `，每周 约 ${wholeDollars(a.weekly / 1_000_000)}` : ""}${a.five_hour ? `，5 小时额度达 ${a.five_hour}% 时暂停` : ""}`;
      case "lend_ended":
        return `${agentName(a.agent)} 对 ${a.to} 的协助已到期`;
      case "plan":
        return a.plan ? `将 ${a.machine} 上 ${agentName(a.agent)} 的套餐设为 ${a.plan}` : `清除 ${a.machine} 上 ${agentName(a.agent)} 的套餐设置`;
      case "stop_acting":
        return `撤销 ${a.machine} 访问的权限`;
      case "relays":
        return `更改 ${a.machine} 连接中枢服务器的方式`;
      case "relay_at":
        return a.addresses.length ? `让 ${a.machine} 替局域网里的机器连中枢` : `${a.machine} 不再替局域网里的机器连中枢`;
      case "direct":
        return a.at.length ? `允许直接连到 ${a.machine}` : `不再允许直接连到 ${a.machine}`;
      case "remove":
        return a.then === "everything"
          ? `移除 ${a.name} 并彻底卸载`
          : a.then === "uninstall"
            ? `移除 ${a.name} 并卸载，保留数据`
            : `移除 ${a.name}`;
      case "uninstall_left":
        return `${a.name} 没卸完：${a.left}`;
      case "update_due":
        return a.version ? `${a.machine} 上线就更新到 ${a.version}` : `撤销 ${a.machine} 上线就更新`;
      case "updated":
        return `${a.by} 把 ${a.machine} 从 ${a.from} 更新到 ${a.to}`;
      case "rename":
        return `把 ${a.machine} 改名为 ${a.to}`;
      case "group":
        return a.group ? `把 ${a.machine} 放进「${a.group}」` : `让 ${a.machine} 不再分组`;
      case "rename_group":
        return a.to ? `把 ${a.owner} 的「${a.from}」改叫「${a.to}」` : `解散 ${a.owner} 的「${a.from}」`;
      case "token": {
        const named = a.label ?? a.name;
        const many = a.uses === 0 ? "，不限台数" : a.uses && a.uses > 1 ? `，${a.uses} 台` : "";
        const what = a.way === "line" || (!a.way && a.register && !a.managed) ? (a.managed ? "受管 Linux 一行命令" : "Linux 一行命令") : a.managed ? "受管机器的入网码" : a.register ? "电脑入网码" : "手机二维码";
        return `生成${what}${named ? `「${named}」` : ""}${many}`;
      }
      case "revoke_token":
        return `作废${a.way === "scan" ? "手机二维码" : a.way === "line" ? "Linux 一行命令" : a.managed ? "受管机器的入网码" : "入网码"}${a.label ? `「${a.label}」` : ""}`;
      case "joined":
        if (a.managed) return `${a.name} 作为受管机器加入`;
        return a.registered ? `${a.name} 加入` : `${a.name} 登录`;
      case "left":
        return `${a.name} 离开`;
      case "allow_acting":
        return `${a.machine} 上的 ${agentName(a.agent)} 获准访问`;
      case "machine_updates": {
        const parts = [a.auto === undefined ? null : a.auto ? "自动更新" : "不自动更新", a.relays === undefined ? null : a.relays ? "替别的机器取安装包" : "不替别的机器取安装包"].filter(Boolean);
        return `把 ${a.machine} 的更新设为${parts.join("、")}`;
      }
      case "allow_sentinel_home":
        return `${a.machine} 上的观测获准访问`;
      case "acting_stopped":
        return `${a.machine} 不再能替 ${a.account} 访问`;
      case "forget":
        return `删除 ${a.conversation.machine} 上的对话 ${a.conversation.resident}`;
      case "forgotten":
        return `${a.on} 上删除 ${a.conversation.resident}`;
      case "dissolve":
        return `解散网络 ${a.name}`;
      case "asset_seal":
        return a.at_start ? "中枢每次启动先封住资产" : "中枢启动时不再封住资产";
      case "settings":
        if (a.background_rate !== undefined) return a.background_rate ? `后台同步限速为每秒 ${megabytes(a.background_rate)} MB` : "后台同步不再限速";
        return a.self_registration ? "开放注册" : "关闭注册";
      case "open_assets":
        return "放开中枢启动时封住的资产";
      case "history":
        return a.on ? "开启笔记" : "关闭笔记";
      case "updates":
        if (a.intake !== undefined) return `中枢取新版本每秒至多 ${megabytes(a.intake)} MB`;
        return a.managed_auto === undefined
          ? `网络的更新改为${a.channel === "beta" ? "测试版" : "正式版"}${a.minimum ? `，至少 ${a.minimum}` : ""}`
          : `${a.minimum ? `提醒低于 ${a.minimum} 的设备更新` : "已关闭版本提醒"}，受管机器${a.managed_auto ? "自动更新" : "不自动更新"}`;
      default:
        return null;
    }
  },
};

export const enMachines: MachinesWords = {
  ...enEndAssist,
  title: "Machines",
  add: "Add",
  here: "this computer",
  superNote: (admin) => `Administrator ${admin} can access all your machines`,
  superShort: (admin) => `Admin ${admin}`,
  online: (since) => `online since ${since}`,
  onlineNow: "online",
  strain: { busy: "busy", stuck: "stuck" },
  strainWhy: { busy: "Busy: work waited over a second for its turn in the last minute", stuck: "Stuck: some work has not moved for over 30 seconds" },
  offline: (since) => (since ? `offline since ${since}` : "offline"),
  unknown: "status unknown",
  factsUnknown: () => "Could not load status",
  formerly: (names) => `formerly ${names.join(", ")}`,
  hubOnline: "connected",
  hubConnecting: "connecting",
  hubDownSince: (at, why) => (why ? `down since ${at}: ${why}` : `down since ${at}`),
  hubOff: "not connected",
  hubIs: "It knows every device in the network, keeps who may use which machine, and passes on what the machines say to each other",
  hubTitle: (name) => `Hub ${name}`,
  hubMachines: (n) => `${n} machine${n === 1 ? "" : "s"}`,
  levelSuper: "administrator",
  levelMember: "member",
  inviteDevice: "Add device",
  manageHub: "Accounts",
  linkOnline: (address) => `connected to ${address}`,
  linkVia: (through, address) => `connected to ${address} through ${through}`,
  linkConnecting: () => "connecting",
  linkStopped: () => "removed by the hub",
  linkDissolved: "network dissolved",
  registeredUnder: (account) => `${account}'s machine`,
  onlyLogins: (accounts) => `signed in to ${accounts}`,
  via: (through) => `reaches the hub through ${through}`,
  viaShort: (through) => `via ${through}`,
  yours: "yours",
  ownedBy: (account) => `${account}'s`,
  sharedInShort: (owner) => `shared by ${owner}`,
  superInShort: (owner) => `member ${owner}'s`,
  sharedIn: (owner) => `Shared with you by ${owner}: you manage it with ${owner} and use all its agents; ${owner} can see what you do on it`,
  superIn: (owner) => `Member ${owner}'s machine, available to you as administrator; ${owner} can see what you do on it`,
  sharedTo: "Shared with",
  shareWaits: (machine) => `In force once ${machine} is online and has cleared what they may not see`,
  assisting: "Assisting",
  takeBack: (to) => `Revoke ${to}`,
  leave: "Stop using it",
  leaveTitle: (machine) => `Stop using ${machine}?`,
  leaveWhat: (owner) => `It is no longer shared with you; ask ${owner} to share it again`,
  endAssist: (to) => `Stop assisting ${to}`,
  separator: ", ",
  reaching: "can access your machines",
  reachingWhat: "You used an agent on this machine, so its agents can access your machines; revoke on the Account page",
  jobs: (n) => `${n} job${n === 1 ? "" : "s"}`,
  home: "Home",
  hosts: "Agents",
  asking: "Checking…",
  notAsked: () => "Could not load agents",
  notInstalled: "not installed",
  loggedIn: "signed in",
  loggedOut: "not signed in",
  loginUnknown: "sign-in unknown",
  toolsIn: "fastctx connected",
  toolsOut: "fastctx not connected",
  toolsOld: "fastctx outdated",
  putIn: "Connect",
  takeOut: "Remove",
  renew: "Update",
  applied: "Done",
  notApplied: failure(enProblems, "Could not complete"),
  unattendedYes: "allowed to run unattended",
  unattendedNo: "not allowed to run unattended",
  allow: "Allow",
  withdraw: "Revoke",
  addHome: "Add login",
  addHomeWhere: (agent) => (agent === "codex" ? "CODEX_HOME directory" : "CLAUDE_CONFIG_DIR directory"),
  addHomeGo: "Add",
  cancel: "Cancel",
  homeAdded: (dir) => `Added ${dir}`,
  hideHome: "Hide",
  hideHomeWhat: "Stop listing and using this login; add its directory again to restore it",
  homeHidden: (name) => `Hid ${name}`,
  homeNotChanged: failure(enProblems, "Could not complete"),
  share: "Share",
  assist: "Assist",
  remove: "Remove",
  assistShort: (owner) => `from ${owner}`,
  assistAgents: (owner) => `${owner}'s agents`,
  assistantNote: "Works on your machines",
  assistantSaid: (owner) => `${owner}'s agent is assisting you`,
  assistantGone: "Login unavailable",
  talk: "New conversation",
  film: {
    captions: ["Your agent works on this computer", "Machines that reach one hub make a network", "It works on any of them: write on gpu, and the job runs there", "Close the computer: the job runs on, and its result waits", "Files go straight between machines, and a machine can be shared"],
    thought: "Thought for 2s",
    ran: "Ran",
    hub: "Hub",
    shared: "Shared with bo",
  },
  filmAgain: "Watch again",
  filmAgainWhat: "What a network does",
  filmClose: "Close",
  newNetwork: "New network",
  joinNetwork: "Join a network",
  map: "Machines: hold the wheel to move, Ctrl and the wheel to zoom, Tab to each machine",
  zoomOut: "Zoom out",
  zoomIn: "Zoom in",
  fit: "Fit",
  scale: "Scale",
  addMachine: "Add a machine",
  waitingJoin: "Waiting to join",
  details: "Details",
  closeDetails: "Hide details",
  actions: "Actions",
  moreActs: "More",
  closeSpot: "Deselect",
  spot: { copy: "Copy address", address: "Address", link: "Connection", machines: "Machines", admin: "Admin", signedIn: "Signed in", state: "Status" },
  tookBack: (to) => `Revoked ${to}`,
  undo: "Undo",
  confirm: "Confirm",
  more: "Details",
  takesDirect: "Other machines may connect to it directly",
  mineGroup: "Mine",
  assistGroup: (owner) => `From ${owner}`,
  groups: {
    group: "Group",
    groupTitle: (machine) => `Put ${machine} in a group`,
    groupMany: (count) => `Put these ${count} in a group`,
    noGroup: "No group",
    newGroup: "New group",
    groupName: "Group name",
    groupGo: "OK",
    cancel: "Cancel",
    more: (group) => `More for ${group}`,
    renameGroup: "Rename group",
    renameGroupTitle: (group) => `Rename “${group}”`,
    endGroup: "Ungroup",
    movedOne: (machine, group) => (group ? `${machine} is in “${group}”` : `${machine} is in no group`),
    movedMany: (count, group) => (group ? `${count} machines are in “${group}”` : `${count} machines are in no group`),
    renamedGroup: (from, to) => `“${from}” is “${to}” now`,
    endedGroup: (group) => `“${group}” is ungrouped`,
    groupNameLong: "A group's name is at most 32 characters",
    groupNameEmpty: "Give the group a name",
  },
  groupSub: (count, online) => `${count}, ${online} online`,
  groupOnline: (online) => `, ${online} online`,
  groupCount: (count) => String(count),
  sharedSection: "Shared with me",
  membersSection: "Other members'",
  assistSection: "Assisting me",
  viewMap: "Map",
  viewList: "List",
  views: "Show as",
  find: {
    find: "Find machines",
    placeholder: "Machine, person or group…",
    found: (total) => `${total} machine${total === 1 ? "" : "s"}`,
    count: (current, total) => `${current} of ${total}`,
    none: "No matches",
    previous: "Previous",
    next: "Next",
    close: "Close find",
  },
  noneFound: "No machine matches",
  listHub: "Hub",
  listMs: (ms) => `${ms} ms`,
  busy: (n) => `${n} agent${n === 1 ? "" : "s"} at work`,
  managed: "Managed",
  managedWhat: "Managed machine: logged in to no account, your agents work on it",
  phone: "Phone",
  phoneWhat: "A phone only signs in to the account; no agent runs on it",
  phoneSince: (at) => `signed in ${at}`,
  removePhone: "Remove",
  removePhoneWhat: (name) => `${name} will be signed out of this account.`,
  visitorMachine: "a visitor's",
  visitorWhat: "A visitor's machine is the visitor's alone: you see whether it is there, and cannot use it",
  visitor: "visitor",
  directMs: (ms) => `${ms} ms`,
  directUp: "Connected",
  directDown: "Not connected",
  directAt: (addresses) => `Direct address here: ${addresses}`,
  directWhy: {
    silent: (seconds) => `connected, then no answer within ${seconds} s`,
    silentShort: "No answer after connecting",
    unreachable: (seconds) => `no connection within ${seconds} s`,
    unreachableShort: "Unreachable",
    refused: "Refused",
    failed: "Could not connect",
    noAddress: "Its address is not known",
    cut: "The connection was cut",
    quiet: (seconds) => `nothing came from it for ${seconds} s`,
    quietShort: "Silent",
    closed: "It closed the connection",
    card: (name) => `through “${name}”`,
    system: "along the system's routes",
    proxy: (at) => `through ${at}`,
    here: "on this machine",
    attempt: (address, route, outcome) => `${address} (${route}): ${outcome}`,
  },
  hintZoom: "Zoom",
  hintPan: "Hold to move",
  framedTitle: (n) => `${n} chosen`,
  framedShare: "Share together",
  framedRemove: "Remove together",
  framedClear: "Clear",
  framedShareTitle: (n) => `Share these ${n}`,
  framedRemoveTitle: (n) => `Remove these ${n}?`,
  framedRemoveWhat: (names) => `${names.join(", ")} will leave the hub and every account; their shares and assistance end, and what this network synced to them is cleared.`,
  allowDirect: "Allow direct connections",
  stopDirect: "Stop direct connections",
  directTitle: (machine) => `Allow direct connections to ${machine}`,
  directAddresses: "Where others connect to it",
  directSeen: "as the hub sees it",
  directCard: "network card",
  directPort: "Port",
  directPickOne: "Choose at least one address",
  directPortWrong: "A port is a number from 1 to 65535",
  directWhat: "Other machines reach it directly, not through the hub, and one cut off from the hub can go through it. The hub tries it once from outside; allow the port in the firewall, security group or router.",
  directGo: "Allow",
  directChecking: "The hub is trying to reach it",
  directAllowed: (machine) => `Allowed direct connections to ${machine}`,
  stopDirectTitle: (machine) => `Stop direct connections to ${machine}?`,
  stopDirectSaid: "What goes between it and other machines will go through the hub.",
  directStopped: (machine) => `No more direct connections to ${machine}`,
  relay: "Relay for machines on this network",
  relayTitle: (machine) => `Let ${machine} relay for machines on its network`,
  relayAddresses: "Where machines on its network reach it",
  relayWhat: "Your machines on this network that cannot reach the hub reach it through this one, joining too. It carries their encrypted connection and reads nothing of it; they are online while it is.",
  relayGo: "Turn on",
  relayStopped: (machine) => `${machine} no longer relays for machines on its network`,
  dissolve: "Dissolve network",
  dissolveTitle: (hub) => `Dissolve ${hub}?`,
  dissolveWhat: (hub, away) =>
    `Every machine and phone leaves ${hub}, its codes stop working, and no one can join it again. This cannot be undone.${away ? ` The ${away} offline now leave when they're next online.` : ""} Fastctx stays on every computer; what this network synced to them is cleared.`,
  dissolveGo: "Dissolve",
  assetSeal: "Seal assets at every start",
  assetSealTitle: (sealing) => (sealing ? "Seal assets at every start?" : "Stop sealing assets at start?"),
  assetSealWhat: (sealing) =>
    sealing
      ? "Each time the hub starts, no machine reads or syncs assets (conversation timelines and the like) until you open them here. It keeps anyone from reading assets under old grants after a whole-machine restore, before you have checked; the price is a click after every restart. Takes effect at the next start."
      : "The hub opens assets as it starts, without waiting for you. Takes effect at the next start.",
  assetSealGo: (sealing) => (sealing ? "Turn on" : "Turn off"),
  openAssets: "Open assets",
  openAssetsTitle: "Open the hub's assets?",
  openAssetsWhat: (why) => `Assets are sealed: ${why}. Check accounts, shares and projects before you open them.`,
  openAssetsGo: "Open",
  pace: "Background sync limit",
  paceState: (rate) => (rate ? `Background sync limit: ${megabytes(rate)} MB a second` : "Background sync limit: none"),
  paceOn: "Limit",
  paceOnSaid: "Background sync between machines through the server is kept to this much a second in all; reading conversations and pages is never limited. Without a limit, the server adjusts to how much is waiting.",
  paceRate: "At most, a second",
  paceUnit: "MB",
  paceRange: (least, most) => `Enter a number from ${least} to ${most}`,
  paceFailed: (why) => `Not saved: ${why}`,
  paceClose: "Close",
  paceDone: "Done",
  dissolvedTitle: (hubs) => `${hubs.join(", ")} ${hubs.length > 1 ? "were" : "was"} dissolved`,
  dissolvedWhat: (phone, many) => `${many ? "Their administrators dissolved them" : "Its administrator dissolved it"}, and this ${phone ? "phone" : "computer"} has left. Fastctx is still here; what ${many ? "they" : "it"} synced here is cleared.`,
  dissolvedSeen: "OK",
  moveHub: "Move to…",
  moveChoose: "Choose the machine to take the hub",
  moveNewServer: "A new server",
  moveWhyNot: {
    offline: "Offline",
    hosts: "The hub is on it",
    moving: (to) => `Moving to ${to}`,
    older: "Its Fastctx is too old",
    system: "The hub runs on Windows and Linux",
    notOwn: "Only the administrator's own machines can take it",
    other: "Cannot take it",
  },
  moveSleeps: "It sleeps; while it does, no machine reaches the hub",
  moveTitle: (to) => `Move the hub to ${to}?`,
  moveCarries: ["Accounts", "Machines", "Rights", "Projects", "Letters"],
  moveSaid: "Nobody signs in again.",
  moveWhat: "The hub's whole directory moves, its identity unchanged. It keeps serving while it copies and pauses only for the switch; then the old place forwards each machine that comes to it until all have followed. The old data is disabled, not deleted; delete it in the hub's details.",
  typeName: (hub) => `Type ${hub} to confirm`,
  moveGo: "Move",
  moveNewTitle: "Move the hub to a new server",
  moveNext: "Next",
  moveStages: { preparing: "Prepare", service: "Install the hub", reaching: "Reach the new place", copying: "Copy the records", switching: "Switch", following: "Wait for every machine", done: "Done", cancelled: "Called off" },
  moveTo: (to) => `Moving to ${to}`,
  moveMoved: (to) => `Moved to ${to}`,
  moveInstallHere: "This computer installs the hub, after one administrator confirmation.",
  moveInstall: "Install",
  moveInstallThere: (machine) => `In Fastctx on ${machine}, press Install, or run in its terminal:`,
  moveInstallCommand: (os) => (os === "windows" ? "fastctx hub arrive" : "sudo fastctx hub arrive"),
  moveCopy: "Copy",
  moveCopied: "Copied",
  moveCall: "Call off the move",
  moveRetry: "Try again",
  moveFollowing: (machines, devices) => [machines ? `${machines} machine${machines === 1 ? "" : "s"}` : "", devices ? `${devices} device${devices === 1 ? "" : "s"}` : ""].filter(Boolean).join(" and ") + " not followed yet",
  moveAllFollowed: "Everything followed",
  moveOldForwards: "The old place forwards",
  moveOldStopped: "The old place stopped; its data is disabled, not deleted",
  moveOldDeleted: "The old data is deleted",
  moveStop: "Stop forwarding",
  moveStopTitle: "Stop the old place forwarding?",
  moveStopSaid: (machines) => `${machines.length ? `${machines.join(", ")} ${machines.length === 1 ? "has" : "have"} not followed; ` : ""}after this they sign in again there, and stay the same machines.`,
  moveDelete: "Delete the old data",
  moveDeleteTitle: "Delete the old place's data?",
  moveDeleteSaid: "Once the hub's data at the old place is deleted, there is no going back to it.",
  log: "Changes",
  logEmpty: "No changes yet",
  logEarlier: "Earlier",
  logFailed: "Could not load",
  logBy: (account, device) => [account, device].filter(Boolean).join(", "),
  logUnverified: "unverified",
  logSaid: (a) => {
    switch (a.change) {
      case "share":
        return a.shared ? `Shared ${a.machine} with ${a.to}` : `Stopped sharing ${a.machine} with ${a.to}`;
      // Assistance, under the names the hub first wrote it under.
      case "lend":
        if (!a.lent) return `Ended the assistance of ${agentName(a.agent)} on ${a.machine} to ${a.to}`;
        return `Let ${agentName(a.agent)} on ${a.machine} assist ${a.to}${a.until ? ` until ${enMoment.stamp(new Date(a.until))}` : ""}${a.daily ? `, ≈ ${wholeDollars(a.daily / 1_000_000)} a day` : ""}${a.weekly ? `, ≈ ${wholeDollars(a.weekly / 1_000_000)} a week` : ""}${a.five_hour ? `, stopping at ${a.five_hour}% of the 5-hour limit` : ""}`;
      case "lend_ended":
        return `The assistance of ${agentName(a.agent)} to ${a.to} reached its end`;
      case "plan":
        return a.plan ? `Marked ${agentName(a.agent)} on ${a.machine} as ${a.plan}` : `Cleared the plan of ${agentName(a.agent)} on ${a.machine}`;
      case "stop_acting":
        return `Revoked ${a.machine}'s access`;
      case "relays":
        return `Changed how ${a.machine} reaches the hub`;
      case "relay_at":
        return a.addresses.length ? `Let ${a.machine} relay for machines on its network` : `${a.machine} no longer relays for machines on its network`;
      case "direct":
        return a.at.length ? `Allowed direct connections to ${a.machine}` : `No more direct connections to ${a.machine}`;
      case "remove":
        return a.then === "everything"
          ? `Removed ${a.name} and everything Fastctx wrote there`
          : a.then === "uninstall"
            ? `Removed ${a.name} and uninstalled Fastctx, keeping its data`
            : `Removed ${a.name}`;
      case "uninstall_left":
        return `${a.name} did not finish uninstalling: ${a.left}`;
      case "update_due":
        return a.version ? `${a.machine} updates to ${a.version} once it is back` : `${a.machine} no longer updates once it is back`;
      case "updated":
        return `${a.by} updated ${a.machine} from ${a.from} to ${a.to}`;
      case "rename":
        return `Renamed ${a.machine} to ${a.to}`;
      case "group":
        return a.group ? `Put ${a.machine} in “${a.group}”` : `Took ${a.machine} out of its group`;
      case "rename_group":
        return a.to ? `Renamed ${a.owner}'s “${a.from}” to “${a.to}”` : `Ungrouped ${a.owner}'s “${a.from}”`;
      case "token": {
        const named = a.label ?? a.name;
        const many = a.uses === 0 ? ", any number" : a.uses && a.uses > 1 ? `, ${a.uses} devices` : "";
        const what = a.way === "line" || (!a.way && a.register && !a.managed) ? (a.managed ? "a managed Linux command" : "a Linux command") : a.managed ? "a code for managed machines" : a.register ? "a computer code" : "a sign-in QR code";
        return `Made ${what}${named ? ` “${named}”` : ""}${many}`;
      }
      case "revoke_token":
        return `Revoked ${a.way === "scan" ? "a sign-in QR code" : a.way === "line" ? "a Linux command" : a.managed ? "a code for managed machines" : "a code"}${a.label ? ` “${a.label}”` : ""}`;
      case "joined":
        if (a.managed) return `${a.name} joined as a managed machine`;
        return a.registered ? `${a.name} joined` : `${a.name} signed in`;
      case "left":
        return `${a.name} left`;
      case "allow_acting":
        return `${agentName(a.agent)} on ${a.machine} was allowed access`;
      case "machine_updates": {
        const parts = [a.auto === undefined ? null : a.auto ? "updates by itself" : "does not update by itself", a.relays === undefined ? null : a.relays ? "fetches packages for others" : "fetches no packages for others"].filter(Boolean);
        return `Set ${a.machine} so it ${parts.join(" and ")}`;
      }
      case "allow_sentinel_home":
        return `Watchers on ${a.machine} were allowed access`;
      case "acting_stopped":
        return `${a.machine} no longer acts for ${a.account}`;
      case "forget":
        return `Deleted conversation ${a.conversation.resident} on ${a.conversation.machine}`;
      case "forgotten":
        return `${a.conversation.resident} deleted on ${a.on}`;
      case "dissolve":
        return `Dissolved the network ${a.name}`;
      case "asset_seal":
        return a.at_start ? "The hub seals assets at every start" : "The hub no longer seals assets at start";
      case "settings":
        if (a.background_rate !== undefined) return a.background_rate ? `Background sync limited to ${megabytes(a.background_rate)} MB a second` : "Background sync no longer limited";
        return a.self_registration ? "Opened sign-up" : "Closed sign-up";
      case "open_assets":
        return "Opened the assets the hub sealed as it started";
      case "history":
        return a.on ? "Turned notes on" : "Turned notes off";
      case "updates":
        if (a.intake !== undefined) return `The hub takes new releases in at ${megabytes(a.intake)} MB a second at most`;
        return a.managed_auto === undefined
          ? `Network updates set to ${a.channel === "beta" ? "beta" : "stable"}${a.minimum ? `, at least ${a.minimum}` : ""}`
          : `${a.minimum ? `Update reminder set for devices below ${a.minimum}` : "Update reminder cleared"}. Managed machines ${a.managed_auto ? "update by themselves" : "do not update by themselves"}`;
      default:
        return null;
    }
  },
};

/** The sheets on a machine: whom its owner shares it with, whom one login
 *  of an agent on it assists, and removing it. */
export interface AccessWords extends EndAssistWords {
  shareTitle(machine: string): string;
  shareWhat: string;
  shareSees: string;
  /** Said to a visitor sharing a machine: whom it goes to is named in full. */
  shareByName: string;
  sharedTo: string;
  /** A share given but not yet in force: the machine clears first. */
  shareWaits(machine: string): string;
  shareGo: string;
  assistTitle(login: string, machine: string): string;
  assistWhat: string;
  assistSees: string;
  assisting: string;
  assistGo: string;
  /** The assist sheet's own: whom it assists, until when, changing it and
   *  ending it. */
  assistWho: string;
  /** The accounts listed under the name as it is typed. */
  assistNames: string;
  assistUntil: string;
  endAssist: string;
  changeUntil: string;
  untilPassed: string;
  /** The weekly and daily allowances, Claude Code's only: amounts in
   *  dollars. */
  weekly: string;
  weeklyHint: string;
  weeklyNone: string;
  weeklyOf(amount: string): string;
  weeklyBad: string;
  /** The Fable limit that comes with a weekly one, half of it, under the
   *  weekly field. */
  fableOf(amount: string): string;
  fableHint: string;
  daily: string;
  dailyHint: string;
  dailyOf(amount: string): string;
  dailyBad: string;
  /** Neither allowance set. */
  noAllowance: string;
  /** The share of the login's own five-hour window past which it assists
   *  no one, for the whole login. */
  fiveHour: string;
  fiveHourHint: string;
  fiveHourNone: string;
  fiveHourOf(percent: number): string;
  fiveHourBad: string;
  /** The window as last read, on hover over its bar: how much is used
   *  and when it starts again, short. */
  fiveHourRead(percent: number, resets: string | null): string;
  fiveHourUnread: string;
  fiveHourReset: string;
  /** The most turns the login runs at once, for the whole login. */
  turns: string;
  turnsHint: string;
  /** None set: Fastctx follows the vendor's rate limits. */
  turnsNone: string;
  turnsOf(turns: number): string;
  turnsUnit: string;
  turnsBad: string;
  /** The most jobs an account a machine is shared with runs there at once. */
  jobsLabel: string;
  jobsHint: string;
  jobsNone: string;
  jobsOf(jobs: number): string;
  jobsUnit: string;
  jobsBad: string;
  change: string;
  save: string;
  cancel: string;
  when: WhenWords;
  moment: MomentWords;
  nobodyYet: string;
  to: string;
  toHint: string;
  takeBack: string;
  removeTitle(machine: string): string;
  removeWhat(machine: string): string;
  removeGo: string;
  reason: string;
  reasonDefault: string;
  working: string;
  close: string;
  failed(why: string): string;
}

export const zhAccess: AccessWords = {
  ...zhEndAssist,
  shareTitle: (machine) => `共享 ${machine}`,
  shareWhat: "对方可使用此机器及其上的所有智能体。",
  shareSees: "对方可以此机器的系统用户身份执行任何操作，包括读取文件与智能体登录凭据。请仅共享给信任的人。",
  shareByName: "请输入对方的完整账号名；该账号在此网络中存在即可共享。",
  sharedTo: "已共享给",
  shareWaits: (machine) => `待 ${machine} 上线并清除对方无权查看的内容后生效`,
  shareGo: "共享",
  assistTitle: (login, machine) => `${machine} 上的 ${login}：协助他人`,
  assistWhat: "仅以此登录协助对方，不共享机器。",
  assistSees: "将使用此登录的订阅额度；运行过程可在本人机器上查看与停止。",
  assisting: "正在协助",
  assistGo: "协助",
  assistWho: "协助对象",
  assistNames: "匹配的账号",
  assistUntil: "截止",
  endAssist: "结束",
  changeUntil: "修改截止时间",
  untilPassed: "截止时间已过",
  weekly: "每周上限",
  weeklyHint: "按 API 标价折算美元；达到即停，随此登录的 7 天额度重置。留空为不限。",
  weeklyNone: "不限",
  weeklyOf: (amount) => `每周 约 ${amount}`,
  fableOf: (amount) => `其中 Fable 至多 ${amount}`,
  fableHint: "Fable 上限自动为每周上限的一半，不可单独设置。",
  weeklyBad: "每周上限须为大于 0 的金额",
  daily: "每天上限",
  dailyHint: "按 API 标价折算美元，以最近 24 小时计；达到即停。留空为不限。",
  dailyOf: (amount) => `每天 约 ${amount}`,
  dailyBad: "每天上限须为大于 0 的金额",
  noAllowance: "不限额",
  fiveHour: "5 小时额度",
  fiveHourHint: "此登录的 5 小时额度用量达到该比例时，暂停协助所有人；本人用量也计入。",
  fiveHourNone: "不限",
  fiveHourOf: (percent) => `达 ${percent}% 暂停`,
  fiveHourBad: "请填写 1 到 100 之间的整数",
  fiveHourRead: (percent, resets) => `已用 ${percent}%${resets ? `，${resets} 重置` : ""}`,
  fiveHourUnread: "尚未读取此登录的 5 小时额度",
  fiveHourReset: "已重置",
  turns: "并发轮数",
  turnsHint: "此登录同时运行的轮数上限，含本人；满额时排队，本人优先。留空则按厂商限速自动调节。",
  turnsNone: "自动",
  turnsOf: (turns) => `至多 ${turns} 轮`,
  turnsUnit: "轮",
  turnsBad: "请填写不小于 1 的整数",
  jobsLabel: "并发作业数",
  jobsHint: "此账号在该机器上同时运行的作业数上限；达到后，须有一条结束才能启动新的。留空为不限。",
  jobsNone: "作业不限",
  jobsOf: (jobs) => `至多 ${jobs} 条作业`,
  jobsUnit: "条",
  jobsBad: "请填写不小于 1 的整数",
  change: "修改",
  save: "保存",
  cancel: "取消",
  when: zhWhen,
  moment: zhMoment,
  nobodyYet: "暂无",
  to: "账号",
  toHint: "对方的账号名",
  takeBack: "收回",
  removeTitle: (machine) => `移除 ${machine}？`,
  removeWhat: (machine) => `${machine} 将断开中枢服务器并退出所有账号，共享与协助随之失效，本网络同步过去的数据将被清除。`,
  removeGo: "移除",
  reason: "原因",
  reasonDefault: "已移除",
  working: "处理中…",
  close: "关闭",
  failed: failure(zhProblems, "操作失败"),
};

export const enAccess: AccessWords = {
  ...enEndAssist,
  shareTitle: (machine) => `Share ${machine}`,
  shareWhat: "They can use this machine and every agent on it.",
  shareSees: "They can do anything this machine's system user can, its files and its agents' login credentials included. Share only with people you trust.",
  shareByName: "Type their whole account name: the machine is shared when this network has that account.",
  sharedTo: "Shared with",
  shareWaits: (machine) => `In force once ${machine} is online and has cleared what they may not see`,
  shareGo: "Share",
  assistTitle: (login, machine) => `Let ${login} on ${machine} assist others`,
  assistWhat: "Only this login assists them, not the machine.",
  assistSees: "It uses this login's subscription. You can see and stop it on your machine.",
  assisting: "Assisting",
  assistGo: "Assist",
  assistWho: "Assist",
  assistNames: "Matching accounts",
  assistUntil: "Ends",
  endAssist: "End",
  changeUntil: "Change when it ends",
  untilPassed: "That time has already passed",
  weekly: "Weekly limit",
  weeklyHint: "Dollars at the API's list prices; reaching it stops them until this login's 7-day limit resets. Empty is no limit.",
  weeklyNone: "No limit",
  weeklyOf: (amount) => `≈ ${amount} a week`,
  fableOf: (amount) => `Fable: up to ${amount} of it`,
  fableHint: "Fable gets half the weekly limit, set for you.",
  weeklyBad: "The weekly limit needs an amount above 0",
  daily: "Daily limit",
  dailyHint: "Dollars at the API's list prices over the last 24 hours; reaching it stops them. Empty is no limit.",
  dailyOf: (amount) => `≈ ${amount} a day`,
  dailyBad: "The daily limit needs an amount above 0",
  noAllowance: "No limit",
  fiveHour: "5-hour limit",
  fiveHourHint: "Once this login's own 5-hour limit is used to this share, it stops assisting anyone. Your own use counts too.",
  fiveHourNone: "No limit",
  fiveHourOf: (percent) => `Stop at ${percent}%`,
  fiveHourBad: "Enter a whole number from 1 to 100",
  fiveHourRead: (percent, resets) => `${percent}% used${resets ? `, resets ${resets}` : ""}`,
  fiveHourUnread: "This login's 5-hour limit has not been read yet",
  fiveHourReset: "Reset",
  turns: "Turns at once",
  turnsHint: "The most turns this login runs at once, yours included; past it they queue, yours first. Left empty, it follows the vendor's rate limits.",
  turnsNone: "Auto",
  turnsOf: (turns) => `At most ${turns}`,
  turnsUnit: "turns",
  turnsBad: "Enter a whole number from 1",
  jobsLabel: "Jobs at once",
  jobsHint: "The most jobs this account runs on this machine at once; past it, one has to end before another starts. Left empty, no limit.",
  jobsNone: "Any jobs",
  jobsOf: (jobs) => `At most ${jobs} jobs`,
  jobsUnit: "jobs",
  jobsBad: "Enter a whole number from 1",
  change: "Change",
  save: "Save",
  cancel: "Cancel",
  when: enWhen,
  moment: enMoment,
  nobodyYet: "None yet",
  to: "Account",
  toHint: "Their account name",
  takeBack: "Revoke",
  removeTitle: (machine) => `Remove ${machine}?`,
  removeWhat: (machine) => `${machine} will disconnect from the hub and sign out of every account; its shares and assistance end, and what this network synced to it is cleared.`,
  removeGo: "Remove",
  reason: "Reason",
  reasonDefault: "removed",
  working: "Working…",
  close: "Close",
  failed: failure(enProblems, "Could not complete"),
};

/** The sheet that adds another device to an account. */
export interface TokenWords {
  title: string;
  kinds: Record<"computer" | "phone" | "server" | "managed", string>;
  /** A Linux host joins over SSH from here, or by the line it runs. */
  ways: Record<"ssh" | "line", string>;
  /** A server added over SSH. */
  added(machine: string): string;
  hub: string;
  account: string;
  name: string;
  nameAuto: string;
  nameSaid: NameSaid;
  valid: string;
  /** How long a code may stay valid: an hour, a day, a week, thirty days,
   *  or as long as it is not revoked. */
  spans: [string, string, string, string, string];
  makeCode: string;
  makeCommand: string;
  making: string;
  qr: string;
  command: string;
  copy: string;
  copied: string;
  again: string;
  close: string;
  problems: ProblemWords;
  /** A code (`world-network.md`, 入网码): its name, how many devices it
   *  lets in, for how long, and once made, how long and for how many; for
   *  managed machines, the three steps of using it and the line. A Linux
   *  line for several hosts names their group. */
  label: string;
  labelHint: string;
  lineHint: string;
  uses: string;
  usesOne: string;
  usesAny: string;
  usesSome: string;
  unit: string;
  usesSaid(most: number): string;
  makeManaged: string;
  codeUntil(at: string, uses: number): string;
  codeLasting(uses: number): string;
  /** The codes made that still let devices in, beside the title. */
  codes: string;
  codesNone: string;
  /** Three steps under drawings; in Chinese a zero-width space marks
   *  where a line may wrap, between phrases, never inside one. */
  steps: [string, string, string];
  /** How each way in is used, in three steps each, under its drawings. */
  joinSteps: Record<"computer" | "phone" | "line" | "windows" | "mac", [string, string, string]>;
  line: string;
  /** A Linux host as a managed machine: the switch, what it means behind a
   *  pointer's rest, and why it cannot be had. */
  managed: string;
  managedWhat: string;
  managedOld: string;
  /** How a managed machine comes in, and what its Windows or Mac line is
   *  run as. */
  managedWays: { code: string; windows: string; mac: string };
  windowsCommand: string;
  macCommand: string;
}

/** How many devices a code lets in, as its line under it says. */
/** A ceiling in bytes a second, as megabytes a second. */
const megabytes = (rate: number) => {
  const value = rate / 1_000_000;
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
};

const zhUses = (uses: number) => (uses === 0 ? "不限台数" : uses === 1 ? "只能进 1 台" : `能进 ${uses} 台`);
const enUses = (uses: number) => (uses === 0 ? "any number of devices" : uses === 1 ? "one device" : `${uses} devices`);

export const zhToken: TokenWords = {
  title: "添加设备",
  kinds: { computer: "电脑", phone: "手机", server: "Linux 主机", managed: "受管机器" },
  ways: { ssh: "经 SSH", line: "一行命令" },
  managedWays: { code: "入网码", windows: "Windows", mac: "Mac" },
  windowsCommand: "以管理员身份运行",
  macCommand: "以 root 身份运行",
  added: (machine) => `${machine} 已加入`,
  hub: "中枢服务器地址",
  account: "账号",
  name: "主机名称",
  nameAuto: "自动",
  nameSaid: zhNameSaid,
  valid: "有效期",
  spans: ["1 小时", "1 天", "7 天", "30 天", "不过期"],
  makeCode: "生成二维码",
  makeCommand: "生成命令",
  making: "正在生成…",
  qr: "登录二维码",
  command: "在主机终端中运行",
  copy: "复制",
  copied: "已复制",
  again: "重新生成",
  close: "关闭",
  problems: zhProblems,
  label: "名称",
  labelHint: "如：机房 A",
  lineHint: "如：GPU 集群",
  uses: "可加入台数",
  usesOne: "1 台",
  usesAny: "不限",
  usesSome: "自定",
  unit: "台",
  usesSaid: (most) => `请填写 1 到 ${most} 之间的台数`,
  makeManaged: "生成入网码",
  codeUntil: (at, uses) => `${at} 前有效，${zhUses(uses)}`,
  codeLasting: (uses) => `不过期，${zhUses(uses)}`,
  codes: "入网码",
  codesNone: "暂无可用的入网码",
  steps: ["切换到使用者\u200b不登录的\u200b系统账户", "安装并\u200b打开 Fastctx", "在「加入网络」中\u200b粘贴"],
  joinSteps: {
    computer: ["在该电脑上\u200b安装并打开 Fastctx", "点击「加入网络」", "填写上方的\u200b地址与账号，\u200b输入密码"],
    phone: ["在手机上\u200b安装并打开 Fastctx", "点击「加入网络」", "扫描\u200b此处生成的码"],
    line: ["生成\u200b下方命令", "在服务器终端中\u200b粘贴运行", "自动安装 Fastctx\u200b并加入网络"],
    windows: ["生成\u200b下方命令", "以管理员身份\u200b打开命令提示符，\u200b粘贴运行", "自动安装 Fastctx，\u200b成为受管机器"],
    mac: ["生成\u200b下方命令", "以\u00a0root\u00a0身份\u200b打开终端，\u200b粘贴运行", "自动安装 Fastctx，\u200b成为受管机器"],
  },
  line: "或在该账户的终端中运行",
  managed: "受管机器",
  managedWhat: "不登录任何账号，仅归本人所有：供你的智能体工作，自身不可使用",
  managedOld: "中枢服务器的 Fastctx 版本过旧，请先更新",
};

export const enToken: TokenWords = {
  title: "Add a device",
  kinds: { computer: "Computer", phone: "Phone", server: "Linux host", managed: "Managed" },
  ways: { ssh: "Over SSH", line: "One command" },
  managedWays: { code: "Code", windows: "Windows", mac: "Mac" },
  windowsCommand: "Run as administrator",
  macCommand: "Run as root",
  added: (machine) => `${machine} joined`,
  hub: "Hub address",
  account: "Account",
  name: "Host name",
  nameAuto: "automatic",
  nameSaid: enNameSaid,
  valid: "Valid for",
  spans: ["1 hour", "1 day", "7 days", "30 days", "Never expires"],
  makeCode: "Create QR code",
  makeCommand: "Create command",
  making: "Creating…",
  qr: "Login QR code",
  command: "Run in the host's terminal",
  copy: "Copy",
  copied: "Copied",
  again: "Create again",
  close: "Close",
  problems: enProblems,
  label: "Name",
  labelHint: "e.g. Lab A",
  lineHint: "e.g. GPU cluster",
  uses: "How many devices",
  usesOne: "One",
  usesAny: "Any",
  usesSome: "Custom",
  unit: "",
  usesSaid: (most) => `Give a number from 1 to ${most}`,
  makeManaged: "Create code",
  codeUntil: (at, uses) => `Valid until ${at}, ${enUses(uses)}`,
  codeLasting: (uses) => `Never expires, ${enUses(uses)}`,
  codes: "Codes",
  codesNone: "No code lets a device in now",
  steps: ["Sign in as a system account no one at it uses", "Install Fastctx and open it", "Paste it in Join a network"],
  joinSteps: {
    computer: ["Install Fastctx on that computer and open it", "Choose Join a network", "Enter the address and account above, and the password"],
    phone: ["Install Fastctx on the phone and open it", "Choose Join a network", "Scan the code made here"],
    line: ["Make the line below", "Paste it in the server's terminal and run it", "It installs Fastctx and joins"],
    windows: ["Make the line below", "Paste it in a Command Prompt run as administrator", "It installs Fastctx as a managed machine"],
    mac: ["Make the line below", "Paste it in a Terminal run as root", "It installs Fastctx as a managed machine"],
  },
  line: "Or run in that account's terminal",
  managed: "Managed machine",
  managedWhat: "Logged in to no account, it is yours alone: your agents work on it, and it uses nothing itself",
  managedOld: "The hub runs an older Fastctx; update it first",
};
