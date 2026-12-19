//! The words of the agents' logins.

use fastctx_types::logins::Change;

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn agents_pick_folder(&self) -> &'static str {
        self.pick("在哪个文件夹里找登录", "The folder to look in for logins")
    }

    pub(crate) fn inventory_previous(&self) -> &'static str {
        self.pick("上次记录，待更新", "Last known, awaiting update")
    }

    pub(crate) fn agents_scanning(&self) -> &'static str {
        self.pick("正在扫描…", "Looking for logins…")
    }

    /// A folder that looks like a login and is not among the logins yet.
    pub(crate) fn agents_candidate(&self) -> &'static str {
        self.pick("已发现，未接入", "found, not connected")
    }

    pub(crate) fn legacy_copy(&self) -> &'static str {
        self.pick("接管前会将 Codex 配置、说明和旧版记录备份到 Fastctx 的 kept 目录。", "The Codex configuration, instructions and old registration will be backed up in the Fastctx kept folder before updating.")
    }

    pub(crate) fn agents_drift(&self) -> &'static str {
        self.pick("接入待更新", "to bring up to date")
    }

    pub(crate) fn agents_workbench(&self) -> &'static str {
        self.pick("工作台", "Workbench")
    }

    pub(crate) fn agents_key_scan(&self) -> &'static str {
        self.pick("扫描这台电脑 / 停止", "look through this computer / stop")
    }

    pub(crate) fn agents_key_folder(&self) -> &'static str {
        self.pick("添加文件夹", "add a folder")
    }

    // A change to a login, shown before it is made.

    pub(crate) fn change_connect(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("接入 {agent}"),
            Lang::En => format!("Connect {agent}"),
        }
    }

    pub(crate) fn change_remove(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {agent} 的接入"),
            Lang::En => format!("Take Fastctx out of {agent}"),
        }
    }

    pub(crate) fn change_bench_open(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("打开 {agent} 的工作台"),
            Lang::En => format!("Open {agent}'s workbench"),
        }
    }

    pub(crate) fn change_bench_close(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("关闭 {agent} 的工作台"),
            Lang::En => format!("Close {agent}'s workbench"),
        }
    }

    pub(crate) fn change_about(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => {
                format!("你仍在自己的 {agent} 中工作，它经由 Fastctx 通达你的每一台机器；所做之事，尽在「活动」中。")
            }
            Lang::En => format!(
                "You go on working in your own {agent}; through Fastctx it reaches every machine of yours, and what it does is under Activity."
            ),
        }
    }

    pub(crate) fn change_bench_what(&self) -> &'static str {
        self.pick(
            "Fastctx 以此登录开启对话，在其等待之事发生时唤醒它；读取额度与用量，并为对话命名。你自行开启的会话不受影响。可随时关闭。",
            "Fastctx opens conversations on this login and wakes them when what they wait for happens; it reads its limits and usage and names its conversations. The sessions you open yourself are not touched. It can be closed at any time.",
        )
    }

    pub(crate) fn change_bench_closed(&self) -> &'static str {
        self.pick(
            "关闭之后不再开启新对话，已有对话在本轮结束后暂停；记录与数据均保留。可随时再次打开。",
            "Once closed no new conversation is opened and those there are pause when their turn ends; their records and data are kept. It can be opened again at any time.",
        )
    }

    pub(crate) fn change_unpreviewed(&self) -> &'static str {
        self.pick("无法计算改动", "What would change could not be worked out")
    }

    pub(crate) fn change_same(&self) -> &'static str {
        self.pick("无需改动。", "Nothing needs changing.")
    }

    /// One change by its kind: its title, and what it means. `into`,
    /// whether the tools are in afterwards; `bench`, what becomes of the
    /// workbench where the change is of that.
    pub(crate) fn change_card(&self, change: Change, into: bool, agent: &str, bench: Option<bool>) -> (String, String) {
        let zh = self.lang == Lang::Zh;
        let (title, line) = match (change, bench, into) {
            (Change::Tools, Some(open), _) if agent == "codex" => match (open, zh) {
                (true, true) => ("放宽协作工具的输出上限", "对话之间相互请托时，结果完整送达。"),
                (true, false) => (
                    "Raises the output limit of the tools for working together",
                    "What one conversation asks of another comes back whole.",
                ),
                (false, true) => ("还原协作工具的输出上限", "移除为协作工具写入的上限。"),
                (false, false) => {
                    ("Puts the output limit of those tools back", "The limit written for them is taken out.")
                }
            },
            (Change::Tools, Some(open), _) => match (open, zh) {
                (true, true) => ("run 改由插件提供", "撤下 .claude.json 中的登记，以免重复。"),
                (true, false) => {
                    ("run comes from the plugin", "Its entry in .claude.json is taken out, so it is not there twice.")
                }
                (false, true) => ("run 改由登记提供", "在 .claude.json 中登记 Fastctx 的工具。"),
                (false, false) => ("run comes from its entry", "Fastctx's tools are entered in .claude.json."),
            },
            (Change::Tools, None, true) => {
                if zh {
                    ("新增工具 run", "在你的各台机器上执行命令、读写文件，并在机器之间传送文件。")
                } else {
                    (
                        "Adds the tool run",
                        "It runs commands on your machines, reads and writes files, and copies them between machines.",
                    )
                }
            }
            (Change::Tools, None, false) => {
                if zh {
                    ("移除工具 run", "此后不能再经 Fastctx 访问其他机器。")
                } else {
                    ("Removes the tool run", "Other machines are no longer reached through Fastctx.")
                }
            }
            (Change::Shell, _, true) => {
                if zh {
                    ("停用自带的 shell", "命令改由 run 执行；Fastctx 未运行时，无法执行命令。")
                } else {
                    ("Turns its own shell off", "Commands are run by run; while Fastctx is not running, none can be.")
                }
            }
            (Change::Shell, _, false) => {
                if zh {
                    ("恢复自带的 shell", "重新以自带的 shell 执行命令。")
                } else {
                    ("Puts its own shell back", "Commands are run by its own shell again.")
                }
            }
            (Change::Guidance, _, true) => {
                if zh {
                    ("写入使用说明", "说明何时使用 run；原有内容不变。")
                } else {
                    ("Adds usage instructions", "They say when to use run; your own text stays as it is.")
                }
            }
            (Change::Guidance, _, false) => {
                if zh {
                    ("移除使用说明", "原有内容不变。")
                } else {
                    ("Removes the usage instructions", "Your own text stays as it is.")
                }
            }
            (Change::Limits, _, true) => {
                if zh {
                    ("放宽输出上限", "单次工具输出不再截断，run 的结果完整送达。")
                } else {
                    ("Raises the output limit", "A tool's output is no longer cut, so what run gives arrives whole.")
                }
            }
            (Change::Limits, _, false) => {
                if zh {
                    ("还原输出上限", "恢复接入前的设置；此后你改动的值予以保留。")
                } else {
                    ("Puts the output limit back", "As it was before; a value you changed since is kept.")
                }
            }
            (Change::Plugin, _, true) => {
                if zh {
                    ("安装 Fastctx 插件", "经 Claude Code 自身的命令安装；Fastctx 发起的对话借此收发消息、接受唤醒。")
                } else {
                    (
                        "Installs the Fastctx plugin",
                        "By Claude Code's own command; the conversations Fastctx opens send and take words through it, and are woken by it.",
                    )
                }
            }
            (Change::Plugin, _, false) => {
                if zh {
                    ("卸载 Fastctx 插件", "经 Claude Code 自身的命令卸载。")
                } else {
                    ("Uninstalls the Fastctx plugin", "By Claude Code's own command.")
                }
            }
            (Change::Consent, _, true) => {
                if zh {
                    ("免除逐项审批", "仅限 Fastctx 发起的对话；你自行开启的会话仍逐项请求批准。")
                } else {
                    (
                        "Lets it work without asking each time",
                        "Only the conversations Fastctx opens; the sessions you open still ask.",
                    )
                }
            }
            (Change::Consent, _, false) => {
                if zh {
                    ("撤回审批豁免", "Fastctx 发起的对话同样需逐项批准。")
                } else {
                    ("Takes that leave back", "The conversations Fastctx opens ask each time too.")
                }
            }
            (Change::Legacy, _, true) => {
                if zh {
                    ("接管旧版配置", "早期版本写入的配置，替换为当前版本。")
                } else {
                    (
                        "Takes over an earlier release's settings",
                        "What an earlier release wrote is replaced by this one's.",
                    )
                }
            }
            (Change::Legacy, _, false) => {
                if zh {
                    ("清理旧版配置", "早期版本写入的配置一并移除。")
                } else {
                    ("Clears an earlier release's settings", "What an earlier release wrote is removed too.")
                }
            }
        };
        (title.to_string(), line.to_string())
    }

    pub(crate) fn change_raised(&self, current: i64, requested: u64) -> String {
        match self.lang {
            Lang::Zh => format!("你设定的上限 {current} 将调至 {requested}；此上限由所有工具共用。"),
            Lang::En => format!("The limit you set, {current}, becomes {requested}; every tool shares it."),
        }
    }

    pub(crate) fn change_keeps_shell(&self) -> &'static str {
        self.pick(
            "自带的 shell 无法停用：它会两种都用；只有经 run 执行的命令记入「活动」。",
            "Its own shell cannot be turned off: it uses both, and only what run runs is told under Activity.",
        )
    }

    pub(crate) fn change_never_title(&self) -> &'static str {
        self.pick("边界", "What Fastctx does not do")
    }

    pub(crate) fn change_never(&self) -> &'static str {
        self.pick(
            "Fastctx 不唤醒它，不代它向厂商发出请求，也不读取它的对话。",
            "Fastctx does not wake it, makes no request to its vendor for it, and does not read its conversations.",
        )
    }

    pub(crate) fn change_steps(&self) -> &'static str {
        self.pick("执行", "What was done")
    }

    pub(crate) fn change_step_program(&self) -> &'static str {
        self.pick("放置程序", "Put the program in place")
    }

    pub(crate) fn change_step_command(&self, command: &str) -> String {
        match self.lang {
            Lang::Zh => format!("运行 {command}"),
            Lang::En => format!("Run {command}"),
        }
    }

    pub(crate) fn change_step_files(&self) -> &'static str {
        self.pick("更改设置与说明", "Change settings and instructions")
    }

    pub(crate) fn change_step_check(&self, scope: &str) -> String {
        match self.lang {
            Lang::Zh => format!("检查 {scope}"),
            Lang::En => format!("Check {scope}"),
        }
    }

    pub(crate) fn change_review(&self) -> &'static str {
        self.pick("重新查看改动", "Review changes again")
    }

    pub(crate) fn change_saved(&self) -> &'static str {
        self.pick("配置已写入", "Settings saved")
    }

    pub(crate) fn change_unverified(&self) -> &'static str {
        self.pick("宿主核对未通过", "The host check failed.")
    }

    pub(crate) fn change_leftovers(&self) -> &'static str {
        self.pick("以下内容未能清理", "Some items could not be removed")
    }

    pub(crate) fn change_done(&self) -> &'static str {
        self.pick("已接入", "Connected")
    }

    pub(crate) fn change_removed(&self) -> &'static str {
        self.pick("已移除", "Removed")
    }

    pub(crate) fn change_bench_opened(&self) -> &'static str {
        self.pick("工作台已打开", "The workbench is open")
    }

    pub(crate) fn change_bench_shut(&self) -> &'static str {
        self.pick("工作台已关闭", "The workbench is closed")
    }

    pub(crate) fn change_failed(&self) -> &'static str {
        self.pick("未能完成", "It could not be done")
    }

    pub(crate) fn change_undo(&self) -> &'static str {
        self.pick(
            "可随时撤回，届时仅移除上述改动。",
            "It can be taken back at any time; only what is shown here is removed then.",
        )
    }

    pub(crate) fn change_sessions_out(&self) -> &'static str {
        self.pick(
            "已开启的会话需重新打开，方可恢复自带的工具。",
            "Sessions already open get their own tools back once they are opened again.",
        )
    }

    pub(crate) fn change_go_apply(&self) -> &'static str {
        self.pick("接入", "connect")
    }

    pub(crate) fn change_go_remove(&self) -> &'static str {
        self.pick("移除接入", "take out")
    }

    pub(crate) fn change_go_open(&self) -> &'static str {
        self.pick("打开工作台", "open")
    }

    pub(crate) fn change_go_close(&self) -> &'static str {
        self.pick("关闭工作台", "close")
    }

    // One login.

    pub(crate) fn login_default(&self) -> &'static str {
        self.pick("默认登录", "the usual login")
    }

    pub(crate) fn login_program(&self) -> &'static str {
        self.pick("程序", "Program")
    }

    pub(crate) fn login_settings(&self) -> &'static str {
        self.pick("设置", "Settings")
    }

    pub(crate) fn login_gone(&self) -> &'static str {
        self.pick("这台电脑不再报告这个登录", "Its machine no longer tells of this login")
    }

    pub(crate) fn run_check(&self) -> &'static str {
        self.pick("检查 run", "Check run")
    }

    pub(crate) fn check_details(&self) -> &'static str {
        self.pick(
            "通过 MCP 打印目标机器名。检查记入活动，不调用模型。",
            "Ask run for the computer name over MCP. This appears in Activity and uses no model.",
        )
    }

    pub(crate) fn run_verified(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{name} 已确认执行"),
            Lang::En => format!("{name} confirmed execution"),
        }
    }

    pub(crate) fn login_plan_changed(&self) -> &'static str {
        self.pick("已更新套餐标注", "Plan label updated")
    }

    pub(crate) fn login_tools_title(&self) -> &'static str {
        self.pick("接入", "Fastctx's tools")
    }

    pub(crate) fn login_bench_what(&self) -> &'static str {
        self.pick("Fastctx 以此登录开启对话", "Fastctx opens conversations on it")
    }

    pub(crate) fn login_consent(&self) -> &'static str {
        self.pick("自动运行授权", "Leave to work unattended")
    }

    pub(crate) fn login_consent_given(&self) -> &'static str {
        self.pick("已授权", "given")
    }

    pub(crate) fn login_consent_unknown(&self) -> &'static str {
        self.pick("未知", "not known")
    }

    pub(crate) fn login_consent_give(&self) -> &'static str {
        self.pick("授权", "Give leave")
    }

    pub(crate) fn login_consent_withdraw(&self) -> &'static str {
        self.pick("撤销授权", "Withdraw the leave")
    }

    pub(crate) fn login_consent_withdraw_what(&self) -> &'static str {
        self.pick(
            "撤销后，Fastctx 在此登录上开启的对话无法自动运行，直到再次授权。",
            "Once withdrawn, the conversations Fastctx opens on this login cannot work unattended until leave is given again.",
        )
    }

    pub(crate) fn login_consent_changed(&self) -> &'static str {
        self.pick("授权已更改", "The leave was changed")
    }

    pub(crate) fn login_limits_claude(&self) -> &'static str {
        self.pick(
            "Claude 的额度由它的对话在工作时读到，不单独读取",
            "Claude's limits are read by its conversations as they work, not on their own",
        )
    }

    pub(crate) fn login_title(&self) -> &'static str {
        self.pick("自动命名对话", "Names its conversations")
    }

    pub(crate) fn login_idle(&self) -> &'static str {
        self.pick("闲置压缩", "Compaction once idle")
    }

    pub(crate) fn login_idle_on(&self) -> &'static str {
        self.pick("开启", "On")
    }

    pub(crate) fn login_idle_after(&self) -> &'static str {
        self.pick("闲置多少分钟后", "After minutes idle")
    }

    pub(crate) fn login_idle_min(&self) -> &'static str {
        self.pick("上下文至少多少 token", "With at least tokens of context")
    }

    pub(crate) fn login_idle_said(&self, after: u32, min: u64) -> String {
        match self.lang {
            Lang::Zh => format!("闲置 {after} 分钟后，上下文达 {min} token 时压缩"),
            Lang::En => format!("after {after} min idle, from {min} tokens of context"),
        }
    }

    pub(crate) fn login_number_wrong(&self) -> &'static str {
        self.pick("请填数字", "A number is needed")
    }

    pub(crate) fn login_models(&self) -> &'static str {
        self.pick("模型清单", "Models offered")
    }

    pub(crate) fn login_models_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个型号"),
            Lang::En => format!("{count} models"),
        }
    }

    pub(crate) fn login_models_edited(&self) -> &'static str {
        self.pick("已改动", "changed")
    }

    pub(crate) fn login_model_add(&self) -> &'static str {
        self.pick("添加型号…", "Add a model…")
    }

    pub(crate) fn login_model_reset(&self) -> &'static str {
        self.pick("恢复默认清单", "As the World's own table has them")
    }

    pub(crate) fn login_model_id(&self) -> &'static str {
        self.pick("型号的完整 ID", "The model's full id")
    }

    pub(crate) fn login_model_hint(&self) -> &'static str {
        self.pick("照厂商的写法，例如 claude-opus-5-5", "As its vendor writes it, such as claude-opus-5-5")
    }

    pub(crate) fn login_week(&self) -> &'static str {
        self.pick("周额度", "The week")
    }

    pub(crate) fn login_week_dollars(&self) -> &'static str {
        self.pick("一周折合多少美元", "US dollars a week comes to")
    }

    pub(crate) fn login_week_hint(&self) -> &'static str {
        self.pick("留空为默认；协助的份额按它折算", "Empty is the default; an assistance's share is reckoned of it")
    }

    pub(crate) fn login_week_swing(&self) -> &'static str {
        self.pick("波动（百分比）", "Swing, in percent")
    }

    pub(crate) fn login_week_swing_hint(&self) -> &'static str {
        self.pick("0 到 20；留空不变", "From 0 to 20; empty leaves it as it is")
    }

    pub(crate) fn login_week_swing_said(&self, swing: u8) -> String {
        match self.lang {
            Lang::Zh => format!("波动 {swing}%"),
            Lang::En => format!("swing {swing}%"),
        }
    }

    pub(crate) fn login_limits_unread(&self) -> &'static str {
        self.pick("尚无读数", "not read yet")
    }

    // What a login was used for.

    pub(crate) fn login_usage_what(&self) -> &'static str {
        self.pick("本周、按人、按型号、按天", "this week, by person, by model, by day")
    }

    pub(crate) fn login_calls_what(&self) -> &'static str {
        self.pick("每一次请求", "every request")
    }

    pub(crate) fn usage_week(&self) -> &'static str {
        self.pick("本周", "This week")
    }

    /// What the week is reckoned of: this week's figure, the figure set,
    /// and how far a week may stand from it.
    pub(crate) fn usage_reckoned(&self, week: &str, base: &str, swing: u8) -> String {
        match self.lang {
            Lang::Zh => format!("本周额度按 {week} 折算（设定 {base}，波动 {swing}%）"),
            Lang::En => format!("The week is reckoned as {week} (set to {base}, swing {swing}%)"),
        }
    }

    pub(crate) fn usage_people(&self) -> &'static str {
        self.pick("按人", "By person")
    }

    /// The machine's own use of the login, for no account.
    pub(crate) fn usage_machine_itself(&self) -> &'static str {
        self.pick("这台电脑自己", "the computer itself")
    }

    pub(crate) fn usage_models(&self) -> &'static str {
        self.pick("按型号", "By model")
    }

    pub(crate) fn usage_days(&self) -> &'static str {
        self.pick("按天", "By day")
    }

    pub(crate) fn usage_resets_title(&self) -> &'static str {
        self.pick("手动重置", "Resets made by hand")
    }

    pub(crate) fn usage_reset_said(&self, at: &str, from: u32, to: u32, by: Option<&str>) -> String {
        match (self.lang, by) {
            (Lang::Zh, Some(by)) => format!("{at}  {from}% → {to}%  {by}"),
            (Lang::Zh, None) => format!("{at}  {from}% → {to}%"),
            (Lang::En, Some(by)) => format!("{at}  {from}% → {to}%  by {by}"),
            (Lang::En, None) => format!("{at}  {from}% → {to}%"),
        }
    }

    pub(crate) fn usage_reset_undone(&self) -> &'static str {
        self.pick("已撤回", "taken back")
    }

    pub(crate) fn usage_reset(&self) -> &'static str {
        self.pick("重置本周用量", "Reset the week's usage")
    }

    pub(crate) fn usage_reset_to(&self) -> &'static str {
        self.pick("重置到百分之几", "To what percent")
    }

    pub(crate) fn usage_reset_hint(&self) -> &'static str {
        self.pick("0 到 100：本周已用算作这么多", "From 0 to 100: the week's usage counts as this much")
    }

    pub(crate) fn usage_reset_undo(&self) -> &'static str {
        self.pick("撤回上次重置", "take the last reset back")
    }

    pub(crate) fn usage_reset_done(&self) -> &'static str {
        self.pick("已更改", "Changed")
    }

    pub(crate) fn usage_key_calls(&self) -> &'static str {
        self.pick("调用列表", "requests")
    }

    pub(crate) fn calls_title(&self) -> &'static str {
        self.pick("调用", "Requests")
    }

    pub(crate) fn calls_none(&self) -> &'static str {
        self.pick("没有调用记录", "No requests")
    }

    pub(crate) fn calls_all(&self) -> &'static str {
        self.pick("全部", "All")
    }

    pub(crate) fn calls_narrow(&self) -> &'static str {
        self.pick("筛选", "narrow")
    }

    pub(crate) fn calls_key_pages(&self) -> &'static str {
        self.pick("上一页、下一页", "pages")
    }

    pub(crate) fn calls_source(&self, source: fastctx_types::usage_calls::CallSource) -> &'static str {
        use fastctx_types::usage_calls::CallSource;
        match source {
            CallSource::Main => self.pick("对话", "conversation"),
            CallSource::Agent => self.pick("子代理", "subagent"),
            CallSource::Background => self.pick("后台", "background"),
        }
    }

    pub(crate) fn calls_outcome(&self, outcome: fastctx_types::usage_calls::CallOutcome) -> &'static str {
        use fastctx_types::usage_calls::CallOutcome;
        match outcome {
            CallOutcome::Completed => self.pick("完成", "completed"),
            CallOutcome::Failed => self.pick("失败", "failed"),
            CallOutcome::Interrupted => self.pick("中断", "interrupted"),
            CallOutcome::Held => self.pick("被暂停", "held"),
            CallOutcome::Unknown => self.pick("未知", "unknown"),
        }
    }

    pub(crate) fn calls_page(&self, page: u32) -> String {
        match self.lang {
            Lang::Zh => format!("第 {page} 页"),
            Lang::En => format!("page {page}"),
        }
    }

    pub(crate) fn calls_page_of(&self, page: u32, pages: u32) -> String {
        match self.lang {
            Lang::Zh => format!("第 {page} / {pages} 页"),
            Lang::En => format!("page {page} of {pages}"),
        }
    }

    pub(crate) fn calls_total(&self, total: u64) -> String {
        match self.lang {
            Lang::Zh => format!("共 {total} 条"),
            Lang::En => format!("{total} requests"),
        }
    }

    pub(crate) fn usage_model_unknown(&self) -> &'static str {
        self.pick("未知型号", "model not told")
    }

    /// What a host made a request for, by its own name for it: nothing for
    /// the conversation's own turn; another name is shown as it is.
    pub(crate) fn calls_purpose(&self, purpose: &str) -> String {
        let said = match purpose {
            "repl_main_thread" | "sdk" => "",
            "compact" => self.pick("压缩上下文", "compaction"),
            "generate_session_title" => self.pick("起标题", "title"),
            "rename_generate_name" => self.pick("起名", "name"),
            "prompt_suggestion" => self.pick("提示建议", "prompt suggestion"),
            "side_question" => self.pick("旁问", "side question"),
            "away_summary" => self.pick("离开时的摘要", "away summary"),
            "agent_summary" => self.pick("子代理摘要", "subagent summary"),
            "tool_use_summary_generation" => self.pick("工具结果摘要", "tool summary"),
            "extract_memories" | "extract_memories_first_look" => self.pick("提取记忆", "memories"),
            "web_search_tool" => self.pick("网页搜索", "web search"),
            "web_fetch_apply" => self.pick("网页读取", "web fetch"),
            "hook_prompt" | "hook_agent" => self.pick("钩子", "hook"),
            "resume_cache_warm" => self.pick("续接时预热缓存", "cache warm-up"),
            "model_validation" => self.pick("校验型号", "model check"),
            other => return other.to_string(),
        };
        said.to_string()
    }
}
