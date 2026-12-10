//! The words of the account's MCP servers, as the graphical interface says
//! them: the list, adding and changing one, bringing them in from where
//! other programs keep theirs, and authorizing one with OAuth.

use crate::words::{Lang, Words};

impl Words {
    /// How many MCP servers an account has.
    pub(crate) fn mcp_summary(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个"),
            Lang::En => count.to_string(),
        }
    }

    pub(crate) fn mcp_about(&self) -> &'static str {
        self.pick(
            "对话可用的 MCP 服务器：命令在哪台电脑上启动，网址由谁连接；每段对话可单独开关",
            "the MCP servers conversations use: where each command starts and who reaches each address; each conversation switches them",
        )
    }

    pub(crate) fn mcp_none(&self) -> &'static str {
        self.pick("暂无 MCP 服务器", "No MCP servers yet")
    }

    pub(crate) fn mcp_remote(&self) -> &'static str {
        self.pick("网址", "By address")
    }

    pub(crate) fn mcp_here(&self) -> &'static str {
        self.pick("本机", "This computer")
    }

    pub(crate) fn mcp_away(&self) -> &'static str {
        self.pick("离线", "Offline")
    }

    pub(crate) fn mcp_missing(&self) -> &'static str {
        self.pick("该机器上没有", "Not on that machine")
    }

    pub(crate) fn mcp_older(&self) -> &'static str {
        self.pick("该机器需先升级", "That machine needs updating")
    }

    pub(crate) fn mcp_failed(&self) -> &'static str {
        self.pick("查询失败", "No answer")
    }

    pub(crate) fn mcp_unknown(&self) -> &'static str {
        self.pick("此版本无法读取这一类", "This release cannot read this kind")
    }

    pub(crate) fn mcp_session_zero(&self) -> &'static str {
        self.pick(
            "在此 Windows 上运行于系统会话 0：可连接本机端口，无法操作桌面窗口",
            "On this Windows machine it starts in the system's session 0: servers that reach a local port work, those that drive desktop windows do not",
        )
    }

    pub(crate) fn mcp_remote_reaches(&self) -> &'static str {
        self.pick("地址与请求头将发送给为你工作的机器", "The address and headers go to the machines that work for you")
    }

    pub(crate) fn mcp_bridged(&self) -> &'static str {
        self.pick(
            "由这台机器连接该服务；请求头与凭据只存在这台机器上",
            "This machine reaches the server; its headers and credentials stay on it",
        )
    }

    pub(crate) fn mcp_needs_auth(&self) -> &'static str {
        self.pick("待授权", "To authorize")
    }

    pub(crate) fn mcp_authorizing(&self) -> &'static str {
        self.pick("授权中", "Authorizing")
    }

    pub(crate) fn mcp_authorized(&self) -> &'static str {
        self.pick("已授权", "Authorized")
    }

    pub(crate) fn mcp_testing(&self) -> &'static str {
        self.pick("测试中", "Trying")
    }

    pub(crate) fn mcp_tools(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个工具"),
            Lang::En if count == 1 => "1 tool".into(),
            Lang::En => format!("{count} tools"),
        }
    }

    pub(crate) fn mcp_no_tools(&self) -> &'static str {
        self.pick("无工具", "No tools")
    }

    pub(crate) fn mcp_did_not_start(&self) -> &'static str {
        self.pick("未能启动", "Did not start")
    }

    pub(crate) fn mcp_log(&self) -> &'static str {
        self.pick("日志", "Log")
    }

    pub(crate) fn mcp_more_tools(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("另 {count} 个"),
            Lang::En => format!("{count} more"),
        }
    }

    pub(crate) fn mcp_acts(&self) -> &'static str {
        self.pick("操作", "Actions")
    }

    pub(crate) fn mcp_test(&self) -> &'static str {
        self.pick("测试", "Try it")
    }

    pub(crate) fn mcp_authorize(&self, again: bool) -> &'static str {
        if again { self.pick("重新授权", "Authorize again") } else { self.pick("授权", "Authorize") }
    }

    pub(crate) fn mcp_edit(&self, refill: bool) -> &'static str {
        if refill { self.pick("重新填写", "Re-enter") } else { self.pick("编辑", "Edit") }
    }

    pub(crate) fn mcp_remove(&self) -> &'static str {
        self.pick("移除", "Remove")
    }

    pub(crate) fn mcp_add(&self) -> &'static str {
        self.pick("添加", "Add")
    }

    pub(crate) fn mcp_import(&self) -> &'static str {
        self.pick("导入", "Import")
    }

    pub(crate) fn mcp_remove_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {name}？"),
            Lang::En => format!("Remove {name}?"),
        }
    }

    pub(crate) fn mcp_remove_command(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("将从 {machine} 删除其命令与环境变量；对话在下次唤醒时不再加载。"),
            Lang::En => format!(
                "Its command and environment are deleted from {machine}; conversations go without it from their next wake."
            ),
        }
    }

    pub(crate) fn mcp_remove_remote(&self) -> &'static str {
        self.pick("对话在下次唤醒时不再加载。", "Conversations go without it from their next wake.")
    }

    pub(crate) fn mcp_removed(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已移除 {name}"),
            Lang::En => format!("{name} removed"),
        }
    }

    pub(crate) fn mcp_kept(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已保存 {name}"),
            Lang::En => format!("{name} saved"),
        }
    }

    pub(crate) fn mcp_kept_many(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已添加 {count} 个"),
            Lang::En => format!("{count} added"),
        }
    }

    pub(crate) fn mcp_kind(&self) -> &'static str {
        self.pick("类型", "Kind")
    }

    pub(crate) fn mcp_kind_command(&self) -> &'static str {
        self.pick("命令", "Command")
    }

    pub(crate) fn mcp_kind_remote(&self) -> &'static str {
        self.pick("网址", "Address")
    }

    pub(crate) fn mcp_kind_bridge(&self) -> &'static str {
        self.pick("经我的机器连接", "Through one of my machines")
    }

    pub(crate) fn mcp_on(&self) -> &'static str {
        self.pick("运行在", "Runs on")
    }

    pub(crate) fn mcp_address(&self) -> &'static str {
        self.pick("地址", "Address")
    }

    pub(crate) fn mcp_transport(&self) -> &'static str {
        self.pick("传输", "Transport")
    }

    pub(crate) fn mcp_headers(&self) -> &'static str {
        self.pick("请求头", "Headers")
    }

    pub(crate) fn mcp_helper(&self) -> &'static str {
        self.pick("请求头助手", "Headers helper")
    }

    pub(crate) fn mcp_client_id(&self) -> &'static str {
        self.pick("客户端 ID", "Client ID")
    }

    pub(crate) fn mcp_client_secret(&self) -> &'static str {
        self.pick("客户端密钥", "Client secret")
    }

    pub(crate) fn mcp_scope(&self) -> &'static str {
        self.pick("权限范围", "Scopes")
    }

    pub(crate) fn mcp_port(&self) -> &'static str {
        self.pick("回调端口", "Callback port")
    }

    pub(crate) fn mcp_set(&self) -> &'static str {
        self.pick("已设置", "Set")
    }

    pub(crate) fn mcp_auth(&self) -> &'static str {
        self.pick("授权", "Authorization")
    }

    pub(crate) fn mcp_stands(&self) -> &'static str {
        self.pick("状态", "State")
    }

    pub(crate) fn mcp_tried(&self) -> &'static str {
        self.pick("测试", "Tried")
    }

    pub(crate) fn mcp_sse(&self) -> &'static str {
        self.pick("旧式 SSE", "Older SSE")
    }

    pub(crate) fn mcp_add_title(&self) -> &'static str {
        self.pick("添加 MCP", "Add an MCP server")
    }

    pub(crate) fn mcp_add_command_about(&self) -> &'static str {
        self.pick("在所选电脑上启动的程序", "A program started on the computer chosen")
    }

    pub(crate) fn mcp_add_remote_about(&self) -> &'static str {
        self.pick("为你工作的机器直接连接这个地址", "The machines that work for you reach the address themselves")
    }

    pub(crate) fn mcp_add_bridge_about(&self) -> &'static str {
        self.pick(
            "OAuth 授权、请求头助手、${环境变量}、WebSocket 与旧式 SSE",
            "OAuth, a headers helper, ${environment variables}, WebSocket and the older SSE",
        )
    }

    pub(crate) fn mcp_paste(&self) -> &'static str {
        self.pick("粘贴 JSON", "Paste JSON")
    }

    pub(crate) fn mcp_paste_about(&self) -> &'static str {
        self.pick("mcpServers 的 JSON，可一次添加多个", "An mcpServers object, several at once")
    }

    pub(crate) fn mcp_edit_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("编辑 {name}"),
            Lang::En => format!("Edit {name}"),
        }
    }

    pub(crate) fn mcp_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub(crate) fn mcp_name_rule(&self) -> &'static str {
        self.pick("只用英文字母、数字、_ 和 -，至多 32 个", "Letters, digits, _ and -, at most 32")
    }

    pub(crate) fn mcp_reserved(&self) -> &'static str {
        self.pick("fastctx 为 Fastctx 自身工具保留", "fastctx is the World's own tools")
    }

    pub(crate) fn mcp_taken(&self) -> &'static str {
        self.pick("名称已存在", "That name is taken")
    }

    pub(crate) fn mcp_command(&self) -> &'static str {
        self.pick("命令", "Command")
    }

    pub(crate) fn mcp_command_hint(&self) -> &'static str {
        self.pick("程序与参数，含空格的用引号括起", "The program and its arguments; quote what holds a space")
    }

    pub(crate) fn mcp_env(&self) -> &'static str {
        self.pick("环境变量", "Environment")
    }

    pub(crate) fn mcp_env_hint(&self) -> &'static str {
        self.pick("可选；KEY=value，一行一个", "Optional; KEY=value, one per line")
    }

    pub(crate) fn mcp_cwd(&self) -> &'static str {
        self.pick("工作目录", "Working folder")
    }

    pub(crate) fn mcp_cwd_hint(&self) -> &'static str {
        self.pick(
            "可选；所选电脑上的绝对路径，留空为用户目录",
            "Optional; an absolute path on that computer, its user's home when empty",
        )
    }

    pub(crate) fn mcp_url_rule(&self, bridge: bool) -> &'static str {
        if bridge {
            self.pick("以 https://、http://、wss:// 或 ws:// 开头", "Starts with https://, http://, wss:// or ws://")
        } else {
            self.pick("以 https:// 或 http:// 开头", "Starts with https:// or http://")
        }
    }

    pub(crate) fn mcp_headers_hint(&self) -> &'static str {
        self.pick("可选；Name: value，一行一个", "Optional; Name: value, one per line")
    }

    pub(crate) fn mcp_headers_kept(&self) -> &'static str {
        self.pick(
            "地址不变时，值留空的请求头保持原值。",
            "At the same address, a header left without a value keeps the one stored.",
        )
    }

    pub(crate) fn mcp_bridge_tip(&self) -> &'static str {
        self.pick(
            "由所选机器连接该服务，支持 OAuth 授权、请求头助手、${环境变量}、WebSocket 与旧式 SSE；请求头与凭据只存在那台机器上。",
            "The machine chosen reaches the server: OAuth, a headers helper, ${environment variables}, WebSocket and the older SSE work so; its headers and credentials stay on that machine.",
        )
    }

    pub(crate) fn mcp_helper_hint(&self) -> &'static str {
        self.pick("可选；输出请求头 JSON 的命令", "Optional; a command printing a JSON object of headers")
    }

    pub(crate) fn mcp_optional(&self) -> &'static str {
        self.pick("可选", "Optional")
    }

    pub(crate) fn mcp_kept_secret(&self) -> &'static str {
        self.pick("已设置；地址不变时留空即保持不变", "Set; left empty at the same address, it stays")
    }

    pub(crate) fn mcp_port_rule(&self) -> &'static str {
        self.pick("回调端口为 1 到 65535 的整数", "The callback port is a whole number from 1 to 65535")
    }

    pub(crate) fn mcp_on_tip(&self) -> &'static str {
        self.pick(
            "命令在所选电脑上启动。连接本机软件（如 Unity、Blender）的，请选择运行该软件的电脑；其他机器上的对话经 Fastctx 调用。",
            "The computer this command starts on. One that drives local software, such as Unity or Blender, runs where that software is open; conversations on other machines reach it through the World.",
        )
    }

    pub(crate) fn mcp_no_machine(&self) -> &'static str {
        self.pick("无可运行命令的在线机器", "No machine to run it on is online")
    }

    pub(crate) fn mcp_no_own_machine(&self) -> &'static str {
        self.pick(
            "无在线的本人电脑；经机器连接的服务只保存在本人的电脑上",
            "None of your own computers is online; a server reached through a machine is kept only on your own",
        )
    }

    pub(crate) fn mcp_pair_wrong(&self, line: &str, shape: &str) -> String {
        match self.lang {
            Lang::Zh => format!("「{line}」不是 {shape} 的写法"),
            Lang::En => format!("「{line}」 is not written as {shape}"),
        }
    }

    pub(crate) fn mcp_add_go(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh if count > 1 => format!("添加 {count} 个"),
            Lang::Zh => "添加".into(),
            Lang::En if count > 1 => format!("Add {count}"),
            Lang::En => "Add".into(),
        }
    }

    pub(crate) fn mcp_save(&self) -> &'static str {
        self.pick("保存", "Save")
    }

    pub(crate) fn mcp_add_failed(&self) -> &'static str {
        self.pick("添加失败", "Could not add")
    }

    pub(crate) fn mcp_json_hint(&self) -> &'static str {
        self.pick(
            "{ \"mcpServers\": { … } }；粘贴即可，Ctrl+J 换行",
            "{ \"mcpServers\": { … } }; paste it, Ctrl+J for a new line",
        )
    }

    pub(crate) fn mcp_not_json(&self) -> &'static str {
        self.pick("不是 JSON", "Not JSON")
    }

    pub(crate) fn mcp_no_servers(&self) -> &'static str {
        self.pick("未包含 MCP 服务器", "No servers in it")
    }

    pub(crate) fn mcp_shape(&self) -> &'static str {
        self.pick("无法识别此 JSON", "Not an mcpServers object")
    }

    pub(crate) fn mcp_names_said(&self) -> &'static str {
        self.pick(
            "名称可改；命令与经机器连接的服务保存在所选电脑上",
            "Names may be changed; commands and servers reached through a machine are kept on the computer chosen",
        )
    }

    pub(crate) fn mcp_import_from(&self) -> &'static str {
        self.pick("从哪台导入", "Import from")
    }

    pub(crate) fn mcp_import_reading(&self) -> &'static str {
        self.pick("正在读", "Reading")
    }

    pub(crate) fn mcp_import_none(&self) -> &'static str {
        self.pick("这台电脑上未找到", "None found on that computer")
    }

    pub(crate) fn mcp_import_had(&self) -> &'static str {
        self.pick("已有", "Added")
    }

    pub(crate) fn mcp_import_plugin(&self, plugin: &str) -> String {
        match self.lang {
            Lang::Zh => format!("Claude Code 插件 {plugin}"),
            Lang::En => format!("Claude Code plugin {plugin}"),
        }
    }

    pub(crate) fn mcp_import_go(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh if count > 0 => format!("导入 {count} 个"),
            Lang::Zh => "导入".into(),
            Lang::En if count > 0 => format!("Import {count}"),
            Lang::En => "Import".into(),
        }
    }

    pub(crate) fn mcp_importing(&self) -> &'static str {
        self.pick("正在导入", "Importing")
    }

    pub(crate) fn mcp_import_failed(&self) -> &'static str {
        self.pick("导入失败", "Could not import")
    }

    pub(crate) fn mcp_import_machine(&self) -> &'static str {
        self.pick("换电脑", "Computer")
    }

    pub(crate) fn mcp_auth_opening(&self) -> &'static str {
        self.pick("正在准备授权地址", "Preparing the address")
    }

    pub(crate) fn mcp_auth_said(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("在浏览器中完成授权后，浏览器会回到 {machine}，授权随即完成。"),
            Lang::En => {
                format!("Once you authorize in the browser, it comes back to {machine}, and the authorization is done.")
            }
        }
    }

    pub(crate) fn mcp_auth_open(&self) -> &'static str {
        self.pick("在浏览器中打开", "Open in the browser")
    }

    pub(crate) fn mcp_auth_opened(&self) -> &'static str {
        self.pick("已在本机浏览器中打开", "Opened in this computer's browser")
    }

    pub(crate) fn mcp_auth_copy(&self) -> &'static str {
        self.pick("复制地址", "Copy the address")
    }

    pub(crate) fn mcp_auth_elsewhere(&self) -> &'static str {
        self.pick(
            "浏览器不在该机器上时，授权后的页面无法打开：请将浏览器地址栏中的完整地址粘贴到这里。",
            "Where the browser is not on that machine, the page it ends on does not open: paste its whole address here.",
        )
    }

    pub(crate) fn mcp_auth_finish(&self) -> &'static str {
        self.pick("完成授权", "Finish")
    }

    pub(crate) fn mcp_auth_finishing(&self) -> &'static str {
        self.pick("正在完成授权", "Finishing")
    }

    pub(crate) fn mcp_auth_waiting(&self) -> &'static str {
        self.pick("等待浏览器返回", "Waiting for the browser")
    }

    pub(crate) fn mcp_auth_done(&self) -> &'static str {
        self.pick("已授权", "Authorized")
    }

    pub(crate) fn mcp_auth_failed(&self) -> &'static str {
        self.pick("授权未完成", "Not authorized")
    }

    pub(crate) fn mcp_auth_again(&self) -> &'static str {
        self.pick("重新开始", "Begin again")
    }
}
