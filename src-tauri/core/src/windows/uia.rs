//! UI Automation: what has the keyboard, and the text around the cursor.
//!
//! The answer comes from the other app, which may be busy or broken, so the
//! questions are asked on a thread of their own that can be left behind.

use crate::desktop::{Field, FieldKind};
use parking_lot::Mutex;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;

/// For the selection, which can be long.
const LIMIT: Duration = Duration::from_millis(660);
/// When UI Automation itself gives up on an app.
const APP_LIMIT: u32 = 1_500;
/// Characters read on each side of the cursor.
const BEFORE: i32 = 80;
const AFTER: i32 = 40;

enum Question {
    /// `None`: the app answered with an error.
    Field(Sender<Option<Field>>),
    /// `None`: the app does not tell.
    Selection(Sender<Option<String>>),
}

#[derive(Default)]
pub struct Uia {
    worker: Mutex<Option<Sender<Question>>>,
}

impl Uia {
    fn ask<T>(&self, make: impl FnOnce(Sender<T>) -> Question, limit: Duration) -> Option<T> {
        let mut worker = self.worker.lock();
        let (reply, answer) = mpsc::channel();
        let tx = worker.get_or_insert_with(start);
        if tx.send(make(reply)).is_err() {
            *worker = None;
            return None;
        }
        match answer.recv_timeout(limit) {
            Ok(a) => Some(a),
            Err(_) => {
                log::info!("uia: no answer in time");
                // Next time with a fresh thread; this one ends when it can.
                *worker = None;
                None
            }
        }
    }

    pub fn field(&self, patience: Duration) -> Option<Field> {
        self.ask(Question::Field, patience).flatten()
    }

    pub fn selection(&self) -> Option<String> {
        self.ask(Question::Selection, LIMIT).flatten()
    }
}

fn start() -> Sender<Question> {
    let (tx, rx) = mpsc::channel::<Question>();
    let _ = std::thread::Builder::new().name("ui automation".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = match CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) {
            Ok(u) => u,
            Err(e) => return log::warn!("uia: {e}"),
        };
        if let Ok(two) = uia.cast::<IUIAutomation2>() {
            let _ = two.SetConnectionTimeout(APP_LIMIT);
            let _ = two.SetTransactionTimeout(APP_LIMIT);
        }
        for q in rx {
            match q {
                Question::Field(reply) => {
                    let _ = reply.send(field(&uia).ok());
                }
                Question::Selection(reply) => {
                    let _ = reply.send(selection(&uia).ok().flatten());
                }
            }
        }
    });
    tx
}

unsafe fn field(uia: &IUIAutomation) -> windows::core::Result<Field> {
    let focus = uia.GetFocusedElement()?;
    // An error here is not a "no": the question stays open.
    if focus.CurrentIsPassword()?.as_bool() {
        return Ok(Field { kind: FieldKind::Password, ..Default::default() });
    }
    let control = focus.CurrentControlType()?;
    let value = focus.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok();
    let writable = value.and_then(|v| v.CurrentIsReadOnly().ok()).map(|r| !r.as_bool());
    let text = focus.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok();
    let kind = judge(control, writable, text.is_some());
    let (before, after) = match text.filter(|_| kind != FieldKind::NotEditable) {
        Some(t) => around(&t).unwrap_or_default(),
        None => Default::default(),
    };
    Ok(Field { kind, before, after })
}

/// Says "no" only when sure: a wrong "no" would keep text from an app that
/// could take it.
fn judge(control: UIA_CONTROLTYPE_ID, writable: Option<bool>, has_text: bool) -> FieldKind {
    if writable == Some(true) {
        return FieldKind::Editable;
    }
    #[allow(non_upper_case_globals)]
    match control {
        UIA_EditControlTypeId if writable == Some(false) => FieldKind::NotEditable,
        UIA_EditControlTypeId => FieldKind::Editable,
        UIA_ButtonControlTypeId | UIA_CheckBoxControlTypeId | UIA_RadioButtonControlTypeId
        | UIA_ListControlTypeId | UIA_ListItemControlTypeId | UIA_TreeControlTypeId | UIA_TreeItemControlTypeId
        | UIA_MenuControlTypeId | UIA_MenuItemControlTypeId | UIA_MenuBarControlTypeId | UIA_TabControlTypeId
        | UIA_TabItemControlTypeId | UIA_ImageControlTypeId | UIA_HyperlinkControlTypeId | UIA_SplitButtonControlTypeId
        | UIA_SliderControlTypeId | UIA_ScrollBarControlTypeId | UIA_ToolBarControlTypeId | UIA_TitleBarControlTypeId
        | UIA_HeaderItemControlTypeId
            if !has_text =>
        {
            FieldKind::NotEditable
        }
        _ => FieldKind::Unknown,
    }
}

/// Text on both sides of the cursor or selection.
unsafe fn around(t: &IUIAutomationTextPattern) -> windows::core::Result<(Option<String>, Option<String>)> {
    let ranges = t.GetSelection()?;
    if ranges.Length()? == 0 {
        return Ok((None, None));
    }
    let here = ranges.GetElement(0)?;
    let before = here.Clone()?;
    before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &here, TextPatternRangeEndpoint_Start)?;
    before.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -BEFORE)?;
    let after = here.Clone()?;
    after.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &here, TextPatternRangeEndpoint_End)?;
    after.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, AFTER)?;
    Ok((Some(tidy(&before.GetText(BEFORE + 1)?.to_string())), Some(tidy(&after.GetText(AFTER + 1)?.to_string()))))
}

/// One kind of line end, and no stand-ins for pictures.
fn tidy(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").replace(['\u{fffc}', '\u{200b}'], "")
}

unsafe fn selection(uia: &IUIAutomation) -> windows::core::Result<Option<String>> {
    let focus = uia.GetFocusedElement()?;
    if focus.CurrentIsPassword()?.as_bool() {
        return Ok(Some(String::new()));
    }
    let Ok(t) = focus.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) else {
        return Ok(None);
    };
    let ranges = t.GetSelection()?;
    let mut all = String::new();
    for i in 0..ranges.Length()? {
        // One more than allowed, so that too long can be told from just right.
        let limit = crate::polish::MAX_SELECTION as i32 * 2 + 2;
        all.push_str(&ranges.GetElement(i)?.GetText(limit)?.to_string());
    }
    Ok(Some(tidy(&all)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sure_cases_are_refused() {
        assert_eq!(judge(UIA_EditControlTypeId, None, true), FieldKind::Editable);
        assert_eq!(judge(UIA_DataItemControlTypeId, Some(true), false), FieldKind::Editable, "a cell in Excel");
        assert_eq!(judge(UIA_ButtonControlTypeId, None, false), FieldKind::NotEditable);
        assert_eq!(judge(UIA_ListItemControlTypeId, None, false), FieldKind::NotEditable, "a file in Explorer");
        assert_eq!(judge(UIA_DocumentControlTypeId, Some(false), true), FieldKind::Unknown, "a page in a browser");
        assert_eq!(judge(UIA_PaneControlTypeId, None, false), FieldKind::Unknown);
        assert_eq!(judge(UIA_EditControlTypeId, Some(false), true), FieldKind::NotEditable);
    }

    #[test]
    fn asking_never_takes_long() {
        let uia = Uia::default();
        let t = std::time::Instant::now();
        let _ = uia.field(Duration::from_millis(200));
        assert!(t.elapsed() < Duration::from_millis(600), "{:?}", t.elapsed());
    }
}
