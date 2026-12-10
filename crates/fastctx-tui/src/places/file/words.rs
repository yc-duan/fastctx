//! The words of files that are not read as text: pictures drawn in the
//! terminal, and what only a program of its own shows; saving them here and
//! opening them with this computer's program. They follow the graphical
//! interface's (`gui/src/files/words.ts`) where it says the same.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn file_reading(&self) -> &'static str {
        self.pick("正在读取…", "Reading…")
    }

    pub(crate) fn file_failed(&self) -> &'static str {
        self.pick("读取失败", "Couldn't read it")
    }

    pub(crate) fn file_not_shown(&self) -> &'static str {
        self.pick("这类文件不在终端里显示", "This kind of file is not shown in a terminal")
    }

    pub(crate) fn file_no_colour(&self) -> &'static str {
        self.pick(
            "这个终端的颜色不够画出图片：可另存，或用本机程序打开",
            "This terminal has too few colours to draw a picture: save it, or open it with this computer's program",
        )
    }

    pub(crate) fn file_save(&self) -> &'static str {
        self.pick("另存", "Save")
    }

    pub(crate) fn file_save_title(&self) -> &'static str {
        self.pick("另存到本机", "Save on this computer")
    }

    pub(crate) fn file_save_to(&self) -> &'static str {
        self.pick("保存到", "Save to")
    }

    pub(crate) fn file_saved(&self, path: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已保存到 {path}"),
            Lang::En => format!("Saved to {path}"),
        }
    }

    pub(crate) fn file_exists(&self) -> &'static str {
        self.pick("已有同名文件，换一个名字", "A file of that name is there: choose another")
    }

    pub(crate) fn file_key_open(&self) -> &'static str {
        self.pick("打开", "Open")
    }

    pub(crate) fn file_opened(&self) -> &'static str {
        self.pick("已交给本机程序打开", "Handed to this computer's program")
    }

    pub(crate) fn file_opening(&self) -> &'static str {
        self.pick("正在取来…", "Bringing it here…")
    }

    pub(crate) fn file_remote(&self) -> &'static str {
        self.pick(
            "经 SSH 连接时，打开的是远端那台电脑上的程序：请另存",
            "Over SSH it would open on the far computer: save it instead",
        )
    }

    pub(crate) fn file_program(&self) -> &'static str {
        self.pick("程序文件不从这里打开：另存后自行处理", "A program is not opened from here: save it and decide")
    }

    pub(crate) fn file_where(&self) -> &'static str {
        self.pick("位置", "Where")
    }

    pub(crate) fn file_kind(&self) -> &'static str {
        self.pick("类型", "Kind")
    }

    pub(crate) fn file_size(&self) -> &'static str {
        self.pick("大小", "Size")
    }

    pub(crate) fn file_pixels(&self, width: u32, height: u32) -> String {
        format!("{width} × {height}")
    }

    pub(crate) fn file_of(&self, at: usize, all: usize) -> String {
        match self.lang {
            Lang::Zh => format!("第 {at} 张，共 {all} 张"),
            Lang::En => format!("{at} of {all}"),
        }
    }

    pub(crate) fn file_key_other(&self) -> &'static str {
        self.pick("上一张 下一张", "Previous, next")
    }

    pub(crate) fn file_look(&self) -> &'static str {
        self.pick("附件与图片", "Files and pictures")
    }

    pub(crate) fn file_key_look(&self) -> &'static str {
        self.pick("看附件", "Files")
    }
}
