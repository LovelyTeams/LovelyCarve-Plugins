//! iOS communications: messages, calls, contacts and mail, notes, calendar and
//! reminders.
//!
//! Analyzers and their sources (below `private/var/mobile`):
//!   messages   Library/SMS/sms.db
//!   drafts     Library/SMS/Drafts
//!   gaps       Library/SMS/sms.db
//!   lookups    Library/IdentityServices/idstatuscache.plist
//!   calls      Library/CallHistoryDB
//!   voicemail  Library/Voicemail
//!   contacts   Library/AddressBook
//!   blocked    Library/Preferences/com.apple.cmfsyncagent.plist
//!   mail       Library/Mail
//!   notes      Containers/Shared/AppGroup/*/NoteStore.sqlite
//!   calendar   Library/Calendar/Calendar.sqlitedb
//!   reminders  Containers/Shared/AppGroup/*/Container_v1/Stores

mod calendar;
mod calls;
mod contacts;
mod mail;
mod messages;
mod notes;
mod people;
mod remains;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn contact(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("ioscomms")
}

fn plan(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosnotes")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.ioscomms")
        .name("iOS通讯")
        .description("iPhone 与 iPad 的短信、通话、联系人与邮件，备忘录、日历与提醒事项")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(
            contact("messages", "短信", messages::run)
                .emits::<messages::Message>()
                .emits::<messages::Version>(),
        )
        .analyzer(contact("drafts", "短信草稿", remains::drafts).emits::<remains::Draft>())
        .analyzer(contact("gaps", "短信删除痕迹", remains::gaps).emits::<remains::Gap>())
        .analyzer(contact("lookups", "查询过的地址", remains::lookups).emits::<remains::Lookup>())
        .analyzer(contact("calls", "通话记录", calls::calls).emits::<calls::Call>())
        .analyzer(contact("voicemail", "语音信箱", calls::voicemail).emits::<calls::Voicemail>())
        .analyzer(contact("contacts", "联系人", contacts::run).emits::<contacts::Contact>())
        .analyzer(contact("blocked", "屏蔽的联系人", calls::blocked).emits::<calls::Blocked>())
        .analyzer(contact("mail", "邮件", mail::run).emits::<mail::Mail>())
        .analyzer(
            plan("notes", "备忘录", notes::run)
                .emits::<notes::Note>()
                .emits::<notes::Attachment>(),
        )
        .analyzer(plan("calendar", "日历", calendar::events).emits::<calendar::Event>())
        .analyzer(plan("reminders", "提醒事项", calendar::reminders).emits::<calendar::Reminder>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
