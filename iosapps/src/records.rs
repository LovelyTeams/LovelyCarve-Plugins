//! The records of the apps. Each app keeps these in its own way; here they read
//! alike, so conversations of every app look and sort the same.

use lovelycarve_ios::{position, present, unix_time, Database};
use lovelycarve_plugin::{
    FileLocation, Geo, Record, Result, Run, SqliteRow, TimeConversion, Timestamp,
};

/// A record whose fields can come from columns of the same names.
pub trait Columns: Record {
    /// `conversion` is that of column `time`; `Unix` stands for any Unix time.
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self;
}

fn time(row: &SqliteRow, conversion: TimeConversion) -> Option<Timestamp> {
    match conversion {
        TimeConversion::Unix => unix_time(row, "time"),
        conversion => row.time("time", conversion),
    }
}

/// Emits an `R` for every row of `sql`; column `pk` numbers the rows of `table`.
pub fn rows<R: Columns>(
    run: &Run,
    database: &Database,
    table: &str,
    conversion: TimeConversion,
    sql: &str,
) -> Result<()> {
    database.records(run, table, sql, |row| Ok(Some(R::of(row, conversion))))
}

/// A message of a conversation.
#[derive(Default, Record)]
#[record(
    id = "app.message",
    label = "消息",
    title = "{kind} {text}",
    icon = "icons/message.svg",
    group = "chat",
    deleted = "deleted",
    messages(body = "text", time = "time", sender = "sender", outgoing = "outgoing"),
    media(field = "attachment")
)]
pub struct Message {
    #[field(label = "时间", timeline = "message")]
    pub time: Option<Timestamp>,
    #[field(label = "会话")]
    pub chat: Option<String>,
    #[field(label = "发送方")]
    pub sender: Option<String>,
    #[field(label = "本机发送")]
    pub outgoing: Option<bool>,
    #[field(label = "内容")]
    pub text: Option<String>,
    #[field(label = "附件")]
    pub attachment: Option<FileLocation>,
    #[field(
        label = "类型",
        kind = "enum",
        choices = "image=图片,video=视频,audio=语音,sticker=表情,document=文件,contact=名片,location=位置,link=链接,call=通话,money=转账与红包,event=会话事件,revoked=已撤回,other=其他"
    )]
    pub kind: Option<String>,
    #[field(label = "位置")]
    pub position: Option<Geo>,
    #[field(label = "已删除", hidden)]
    pub deleted: bool,
    #[field(label = "会话标识", hidden)]
    pub chat_id: Option<String>,
    #[field(label = "消息标识", key, hidden)]
    pub id: Option<String>,
}

impl Columns for Message {
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self {
        Self {
            time: time(row, conversion),
            chat: present(row.read("chat")).or_else(|| row.read("chat_id")),
            sender: present(row.read("sender")),
            outgoing: row.read("outgoing"),
            text: present(row.read("text")),
            attachment: None,
            kind: row.read("kind"),
            position: position(row.read("latitude"), row.read("longitude"), None),
            deleted: row.read("deleted").unwrap_or_default(),
            chat_id: row.read("chat_id"),
            id: row.read("id").or_else(|| row.read("pk")),
        }
    }
}

/// Someone the account knows.
#[derive(Default, Record)]
#[record(
    id = "app.contact",
    label = "联系人",
    title = "{name}",
    icon = "icons/contact.svg",
    contact(id = "account", name = "name")
)]
pub struct Contact {
    #[field(label = "姓名")]
    pub name: Option<String>,
    #[field(label = "备注")]
    pub remark: Option<String>,
    #[field(label = "用户名")]
    pub username: Option<String>,
    #[field(label = "电话")]
    pub phone: Option<String>,
    #[field(label = "邮箱")]
    pub email: Option<String>,
    #[field(label = "签名")]
    pub about: Option<String>,
    #[field(label = "更新时间", timeline = "modified")]
    pub time: Option<Timestamp>,
    #[field(label = "已屏蔽", hidden)]
    pub blocked: Option<bool>,
    #[field(label = "账号标识", key)]
    pub account: Option<String>,
}

impl Columns for Contact {
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self {
        Self {
            name: present(row.read("name")),
            remark: present(row.read("remark")),
            username: present(row.read("username")),
            phone: present(row.read("phone")),
            email: present(row.read("email")),
            about: present(row.read("about")),
            time: time(row, conversion),
            blocked: row.read("blocked"),
            account: present(row.read("account")),
        }
    }
}

/// A conversation of several people.
#[derive(Default, Record)]
#[record(
    id = "app.group",
    label = "群组",
    title = "{name}",
    icon = "icons/group.svg"
)]
pub struct Group {
    #[field(label = "名称")]
    pub name: Option<String>,
    #[field(label = "成员")]
    pub members: Vec<String>,
    #[field(label = "创建者")]
    pub owner: Option<String>,
    #[field(label = "创建时间", timeline = "created")]
    pub created: Option<Timestamp>,
    #[field(label = "说明")]
    pub about: Option<String>,
    #[field(label = "群组标识", key)]
    pub account: Option<String>,
}

impl Columns for Group {
    /// Column `members` has a line for each.
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self {
        let members: String = row.read("members").unwrap_or_default();
        Self {
            name: present(row.read("name")),
            members: members.lines().map(str::to_owned).collect(),
            owner: present(row.read("owner")),
            created: time(row, conversion),
            about: present(row.read("about")),
            account: present(row.read("account")),
        }
    }
}

/// A call made in the app.
#[derive(Default, Record)]
#[record(
    id = "app.call",
    label = "通话",
    title = "{party}",
    icon = "icons/call.svg",
    call(
        party = "party",
        time = "time",
        duration = "duration",
        direction = "direction"
    )
)]
pub struct Call {
    #[field(label = "时间", timeline = "call", key)]
    pub time: Option<Timestamp>,
    #[field(label = "对方", key)]
    pub party: Option<String>,
    #[field(label = "方向", kind = "enum", choices = "incoming=呼入,outgoing=呼出")]
    pub direction: Option<String>,
    #[field(label = "时长", kind = "duration")]
    pub duration: Option<f64>,
    #[field(
        label = "结果",
        kind = "enum",
        choices = "ended=已结束,missed=未接,rejected=已拒绝"
    )]
    pub outcome: Option<String>,
    #[field(label = "视频通话")]
    pub video: Option<bool>,
}

impl Columns for Call {
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self {
        let outgoing: Option<bool> = row.read("outgoing");
        Self {
            time: time(row, conversion),
            party: present(row.read("party")),
            direction: outgoing.map(|outgoing| direction(outgoing).to_owned()),
            duration: row.read("duration"),
            outcome: row.read("outcome"),
            video: row.read("video"),
        }
    }
}

pub fn direction(outgoing: bool) -> &'static str {
    if outgoing {
        "outgoing"
    } else {
        "incoming"
    }
}

/// An account signed in on the device.
#[derive(Default, Record)]
#[record(
    id = "app.account",
    label = "本机账号",
    title = "{name}",
    icon = "icons/account.svg",
    account(id = "account", name = "name")
)]
pub struct Account {
    #[field(label = "姓名")]
    pub name: Option<String>,
    #[field(label = "用户名")]
    pub username: Option<String>,
    #[field(label = "电话")]
    pub phone: Option<String>,
    #[field(label = "邮箱")]
    pub email: Option<String>,
    #[field(label = "注册时间", timeline = "created")]
    pub created: Option<Timestamp>,
    #[field(label = "账号标识", key)]
    pub account: Option<String>,
}

impl Columns for Account {
    fn of(row: &SqliteRow, conversion: TimeConversion) -> Self {
        Self {
            name: present(row.read("name")),
            username: present(row.read("username")),
            phone: present(row.read("phone")),
            email: present(row.read("email")),
            created: time(row, conversion),
            account: present(row.read("account")),
        }
    }
}
