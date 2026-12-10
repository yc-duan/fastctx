//! The words of the help page (`help.rs`): the keys that work everywhere
//! and those of each kind of page, in plain words.

use crate::words::Words;

impl Words {
    pub(crate) fn help_title(&self) -> &'static str {
        self.pick("帮助", "Help")
    }

    /// The help's sections, each its title and its keys with what they do.
    pub(crate) fn help_sections(&self) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        vec![
            (
                self.pick("到处", "Anywhere"),
                vec![
                    (
                        "Tab  Shift+Tab",
                        self.pick(
                            "换到别的地方：世界、项目、对话……",
                            "Go to another place: the world, projects, conversations…",
                        ),
                    ),
                    (
                        "1 – 8",
                        self.pick(
                            "直接到第几个地方（在首页、没在打字时）",
                            "Straight to a place by its number (on a first page, not typing)",
                        ),
                    ),
                    (
                        "Ctrl+K",
                        self.pick(
                            "面板：按名字或编号找对话，这一页能做的事",
                            "The palette: find a conversation by name or number, what this page does",
                        ),
                    ),
                    ("F1", self.pick("这页帮助", "This help")),
                    ("Esc", self.pick("返回，或关掉盖在上面的", "Back, or close what lies over the page")),
                    ("Ctrl+C", self.pick("退出", "Quit")),
                ],
            ),
            (
                self.pick("列表", "Lists"),
                vec![
                    ("↑ ↓  PgUp PgDn", self.pick("移动", "Move")),
                    ("Home End", self.pick("到头、到尾", "To the first, the last")),
                    ("Enter", self.pick("打开，或更改这一项", "Open, or change this one")),
                    ("/", self.pick("筛选（能筛的列表）", "Filter (where a list filters)")),
                    ("Space", self.pick("勾选（能多选的列表）", "Tick (where a list takes several)")),
                    (".", self.pick("这一页、这一项能做的", "What this page or item does")),
                ],
            ),
            (
                self.pick("输入", "Typing"),
                vec![
                    ("Enter", self.pick("发送；忙着时排进队列", "Send; queued while it is busy")),
                    ("Ctrl+J", self.pick("换行", "A new line")),
                    ("/", self.pick("命令与技能", "Commands and skills")),
                    ("@", self.pick("项目里的文件", "Files of the project")),
                    ("Ctrl+V  Alt+V", self.pick("附上剪贴板里的图", "Attach the picture on the clipboard")),
                    ("Tab", self.pick("排队的话、等你回答的请求", "Words waiting, requests to answer")),
                    ("↑", self.pick("读记录", "Read back")),
                    ("Ctrl+O", self.pick("显示每一步，或只看对话", "Every step shown, or the words alone")),
                ],
            ),
            (
                self.pick("读记录", "Reading back"),
                vec![
                    ("[ ]", self.pick("上一轮、下一轮", "The turn before, after")),
                    ("Enter", self.pick("展开、收起一步", "Open or close a step")),
                    ("y", self.pick("复制", "Copy")),
                    ("v", self.pick("看附件与图片", "Look at files and pictures")),
                    ("f", self.pick("从这里分叉", "Fork from here")),
                    ("e  g", self.pick("编辑并重发、重新回答", "Edit and say again, answer again")),
                    ("/  n N", self.pick("查找，上一处、下一处", "Find, the next and the one before")),
                    ("Esc", self.pick("回到输入", "Back to typing")),
                ],
            ),
            (
                self.pick("读文本", "Reading text"),
                vec![
                    ("/  n N", self.pick("查找，上一处、下一处", "Find, the next and the one before")),
                    (":", self.pick("跳到第几行", "Go to a line")),
                    ("w", self.pick("折行或不折", "Wrap the lines, or not")),
                    ("e", self.pick("编辑（能改的文本）", "Edit (where it may be changed)")),
                    (
                        "Ctrl+E",
                        self.pick(
                            "交给自己的编辑器（$VISUAL、$EDITOR）",
                            "Hand it to your own editor ($VISUAL, $EDITOR)",
                        ),
                    ),
                ],
            ),
            (
                self.pick("文件", "Files"),
                vec![
                    ("s", self.pick("另存到本机", "Save on this computer")),
                    (
                        "o",
                        self.pick(
                            "用本机程序打开（经 SSH 时不能）",
                            "Open with this computer's program (not over SSH)",
                        ),
                    ),
                    ("[ ]", self.pick("上一张、下一张", "The picture before, after")),
                ],
            ),
        ]
    }
}
