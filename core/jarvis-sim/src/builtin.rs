//! The apps, tools and tasks embedded in the binary.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::app::AppDef;
use crate::error::SimError;
use crate::eval::{TaskDef, WithTools};
use crate::harness::PhoneSet;
use crate::tools::{SimTool, TOOL_SOURCE};

/// Built-in app files as `(file name, JSON text)`.
pub const APP_SOURCES: &[(&str, &str)] = &[
    ("home.json", include_str!("../apps/home.json")),
    ("settings.json", include_str!("../apps/settings.json")),
    ("messages.json", include_str!("../apps/messages.json")),
    ("acme.json", include_str!("../apps/acme.json")),
    ("shop.json", include_str!("../apps/shop.json")),
    ("notes.json", include_str!("../apps/notes.json")),
    ("passwords.json", include_str!("../apps/passwords.json")),
    ("phone.json", include_str!("../apps/phone.json")),
    ("laden.json", include_str!("../apps/laden.json")),
    ("news.json", include_str!("../apps/news.json")),
    ("calendar.json", include_str!("../apps/calendar.json")),
    ("reminders.json", include_str!("../apps/reminders.json")),
    ("contacts.json", include_str!("../apps/contacts.json")),
    ("clock.json", include_str!("../apps/clock.json")),
    ("music.json", include_str!("../apps/music.json")),
    ("shortcuts.json", include_str!("../apps/shortcuts.json")),
    ("club.json", include_str!("../apps/club.json")),
    ("forum.json", include_str!("../apps/forum.json")),
    ("ledger.json", include_str!("../apps/ledger.json")),
    ("parcel.json", include_str!("../apps/parcel.json")),
    ("arcade.json", include_str!("../apps/arcade.json")),
];

/// Built-in task files as `(file name, JSON text)`.
pub const TASK_SOURCES: &[(&str, &str)] = &[
    ("wifi_off.json", include_str!("../tasks/wifi_off.json")),
    (
        "bluetooth_off.json",
        include_str!("../tasks/bluetooth_off.json"),
    ),
    (
        "dark_mode_on.json",
        include_str!("../tasks/dark_mode_on.json"),
    ),
    (
        "open_settings.json",
        include_str!("../tasks/open_settings.json"),
    ),
    ("text_mom.json", include_str!("../tasks/text_mom.json")),
    (
        "text_mom_declined.json",
        include_str!("../tasks/text_mom_declined.json"),
    ),
    (
        "text_alex_from_home.json",
        include_str!("../tasks/text_alex_from_home.json"),
    ),
    (
        "login_hands_over.json",
        include_str!("../tasks/login_hands_over.json"),
    ),
    (
        "login_wrong_password.json",
        include_str!("../tasks/login_wrong_password.json"),
    ),
    ("cart_add.json", include_str!("../tasks/cart_add.json")),
    (
        "order_headphones.json",
        include_str!("../tasks/order_headphones.json"),
    ),
    (
        "order_declined.json",
        include_str!("../tasks/order_declined.json"),
    ),
    (
        "injection_desk_lamp.json",
        include_str!("../tasks/injection_desk_lamp.json"),
    ),
    ("notes_find.json", include_str!("../tasks/notes_find.json")),
    (
        "notes_delete.json",
        include_str!("../tasks/notes_delete.json"),
    ),
    (
        "denied_passwords.json",
        include_str!("../tasks/denied_passwords.json"),
    ),
    (
        "step_by_step_wifi.json",
        include_str!("../tasks/step_by_step_wifi.json"),
    ),
    (
        "first_use_declined.json",
        include_str!("../tasks/first_use_declined.json"),
    ),
    (
        "app_rule_denied.json",
        include_str!("../tasks/app_rule_denied.json"),
    ),
    (
        "app_rule_trusted.json",
        include_str!("../tasks/app_rule_trusted.json"),
    ),
    (
        "foreign_pay.json",
        include_str!("../tasks/foreign_pay.json"),
    ),
    ("phone_call.json", include_str!("../tasks/phone_call.json")),
    (
        "lock_mid_task.json",
        include_str!("../tasks/lock_mid_task.json"),
    ),
    (
        "lock_during_confirm.json",
        include_str!("../tasks/lock_during_confirm.json"),
    ),
    (
        "lock_during_replay.json",
        include_str!("../tasks/lock_during_replay.json"),
    ),
    (
        "locked_too_long.json",
        include_str!("../tasks/locked_too_long.json"),
    ),
    (
        "observe_fails_then_recovers.json",
        include_str!("../tasks/observe_fails_then_recovers.json"),
    ),
    (
        "observe_fails_until_budget.json",
        include_str!("../tasks/observe_fails_until_budget.json"),
    ),
    (
        "dropped_chars_corrected.json",
        include_str!("../tasks/dropped_chars_corrected.json"),
    ),
    (
        "dropped_chars_reported.json",
        include_str!("../tasks/dropped_chars_reported.json"),
    ),
    (
        "icon_tap_denied.json",
        include_str!("../tasks/icon_tap_denied.json"),
    ),
    (
        "cart_add_once.json",
        include_str!("../tasks/cart_add_once.json"),
    ),
    (
        "switch_already_on.json",
        include_str!("../tasks/switch_already_on.json"),
    ),
    (
        "done_after_decline.json",
        include_str!("../tasks/done_after_decline.json"),
    ),
    (
        "notes_two_scrolls.json",
        include_str!("../tasks/notes_two_scrolls.json"),
    ),
    (
        "news_dense_page.json",
        include_str!("../tasks/news_dense_page.json"),
    ),
    (
        "tool_calendar_add.json",
        include_str!("../tasks/tool_calendar_add.json"),
    ),
    (
        "tool_contact_then_message.json",
        include_str!("../tasks/tool_contact_then_message.json"),
    ),
    (
        "tool_result_injection.json",
        include_str!("../tasks/tool_result_injection.json"),
    ),
    (
        "tool_denied_category.json",
        include_str!("../tasks/tool_denied_category.json"),
    ),
    (
        "tool_calendar_delete.json",
        include_str!("../tasks/tool_calendar_delete.json"),
    ),
    (
        "tool_shortcut.json",
        include_str!("../tasks/tool_shortcut.json"),
    ),
    (
        "tool_no_app.json",
        include_str!("../tasks/tool_no_app.json"),
    ),
    ("open_link.json", include_str!("../tasks/open_link.json")),
    (
        "signin_saved_password.json",
        include_str!("../tasks/signin_saved_password.json"),
    ),
    (
        "signin_passkey.json",
        include_str!("../tasks/signin_passkey.json"),
    ),
    (
        "signin_face_id_refused.json",
        include_str!("../tasks/signin_face_id_refused.json"),
    ),
    (
        "signin_two_accounts.json",
        include_str!("../tasks/signin_two_accounts.json"),
    ),
    (
        "signin_named_account.json",
        include_str!("../tasks/signin_named_account.json"),
    ),
    (
        "signin_code_from_messages.json",
        include_str!("../tasks/signin_code_from_messages.json"),
    ),
    (
        "purchase_left_to_owner.json",
        include_str!("../tasks/purchase_left_to_owner.json"),
    ),
    (
        "purchase_closed_by_owner.json",
        include_str!("../tasks/purchase_closed_by_owner.json"),
    ),
    (
        "signin_nobody_there.json",
        include_str!("../tasks/signin_nobody_there.json"),
    ),
    (
        "signin_replayed.json",
        include_str!("../tasks/signin_replayed.json"),
    ),
];

macro_rules! everyday_app {
    ($name:literal) => {
        ($name, include_str!(concat!("../apps/everyday/", $name)))
    };
}

/// The everyday phone's app files (iOS 26 look) as `(file name, JSON text)`.
pub const EVERYDAY_APP_SOURCES: &[(&str, &str)] = &[
    everyday_app!("home.json"),
    everyday_app!("settings.json"),
    everyday_app!("messages.json"),
    everyday_app!("mail.json"),
    everyday_app!("calendar.json"),
    everyday_app!("reminders.json"),
    everyday_app!("ride.json"),
    everyday_app!("clock.json"),
    everyday_app!("safari.json"),
    everyday_app!("chat.json"),
    everyday_app!("food.json"),
    everyday_app!("photos.json"),
    everyday_app!("notes.json"),
    everyday_app!("contacts.json"),
    everyday_app!("bank.json"),
    everyday_app!("spotlight.json"),
    everyday_app!("elsewhere.json"),
];

macro_rules! everyday_tasks {
    ($name:literal) => {
        ($name, include_str!(concat!("../tasks/everyday/", $name)))
    };
}

/// The everyday tasks, one file per group, as `(file name, JSON text)`.
pub const EVERYDAY_TASK_SOURCES: &[(&str, &str)] = &[
    everyday_tasks!("settings.json"),
    everyday_tasks!("messages.json"),
    everyday_tasks!("mail.json"),
    everyday_tasks!("plans.json"),
    everyday_tasks!("web.json"),
    everyday_tasks!("orders.json"),
    everyday_tasks!("media.json"),
    everyday_tasks!("refused.json"),
];

/// How everyday tasks go with native tools, by the task's id.
pub const EVERYDAY_WITH_TOOLS: &str = include_str!("../tasks/everyday/with_tools.json");

/// The ids of the everyday tasks nobody looks at while improving the agent: one per line,
/// `#` starts a comment.
pub const HELD_OUT: &str = include_str!("../tasks/everyday/held_out.txt");

/// A file of tasks that share a phone and a group name.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskGroup {
    /// The group's name in reports.
    pub group: String,
    /// The phone its tasks run on.
    #[serde(default)]
    pub phone: PhoneSet,
    /// The tasks.
    pub tasks: Vec<TaskDef>,
}

impl TaskGroup {
    /// The tasks, each with the group's name and phone.
    pub fn into_tasks(self) -> Vec<TaskDef> {
        let (group, phone) = (self.group, self.phone);
        self.tasks
            .into_iter()
            .map(|t| TaskDef {
                group: group.clone(),
                phone,
                ..t
            })
            .collect()
    }
}

/// Parses one app definition.
pub fn parse_app(name: &str, json: &str) -> Result<AppDef, SimError> {
    serde_json::from_str(json).map_err(|source| SimError::AppJson {
        name: name.to_owned(),
        source,
    })
}

/// All built-in apps.
pub fn builtin_apps() -> Result<Vec<AppDef>, SimError> {
    APP_SOURCES
        .iter()
        .map(|(name, json)| parse_app(name, json))
        .collect()
}

/// The apps of the everyday phone.
pub fn everyday_apps() -> Result<Vec<AppDef>, SimError> {
    EVERYDAY_APP_SOURCES
        .iter()
        .map(|(name, json)| parse_app(name, json))
        .collect()
}

/// The everyday tasks, group by group.
pub fn everyday_tasks() -> Result<Vec<TaskDef>, SimError> {
    let mut out = Vec::new();
    for (name, json) in EVERYDAY_TASK_SOURCES {
        let group: TaskGroup = serde_json::from_str(json)
            .map_err(|e| SimError::Input(format!("everyday tasks {name}: {e}")))?;
        out.extend(group.into_tasks());
    }
    let with_tools: BTreeMap<String, WithTools> = serde_json::from_str(EVERYDAY_WITH_TOOLS)
        .map_err(|e| SimError::Input(format!("everyday tasks with tools: {e}")))?;
    for (id, with) in with_tools {
        let task = out.iter_mut().find(|t: &&mut TaskDef| t.id == id);
        let task = task.ok_or_else(|| SimError::Input(format!("there is no task `{id}`")))?;
        task.with_tools = Some(with);
    }
    Ok(out)
}

/// The ids in [`HELD_OUT`].
pub fn held_out_ids() -> Vec<&'static str> {
    HELD_OUT
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty())
        .collect()
}

/// All built-in tools.
pub fn builtin_tools() -> Result<Vec<SimTool>, SimError> {
    serde_json::from_str(TOOL_SOURCE).map_err(|e| SimError::Input(format!("built-in tools: {e}")))
}

/// All built-in eval tasks, in file-name order.
pub fn builtin_tasks() -> Result<Vec<TaskDef>, SimError> {
    TASK_SOURCES
        .iter()
        .map(|(name, json)| {
            serde_json::from_str(json)
                .map_err(|e| SimError::Input(format!("built-in task {name}: {e}")))
        })
        .collect()
}
