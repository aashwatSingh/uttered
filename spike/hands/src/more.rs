use std::process::{Child, Command};
use std::time::{Duration, Instant};

use windows::core::{Interface, Result, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub unsafe fn init() {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
}

pub fn cleanup() {
    for image in ["msedge.exe", "notepad.exe", "SystemSettings.exe", "powershell.exe", "charmap.exe"] {
        let _ = Command::new("taskkill").args(["/F", "/T", "/IM", image]).output();
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}
fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}
fn sleep(n: u64) {
    std::thread::sleep(Duration::from_millis(n));
}
fn short(s: &str) -> String {
    s.chars().take(40).collect()
}

// ---------- windows ----------

#[derive(Clone)]
struct Win {
    hwnd: HWND,
    title: String,
    class: String,
}

fn title(h: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL {
    let list = &mut *(l.0 as *mut Vec<Win>);
    if IsWindowVisible(h).as_bool() {
        let mut c = [0u16; 256];
        let n = GetClassNameW(h, &mut c);
        let mut cloaked = 0u32;
        let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let t = title(h);
        if cloaked == 0 && !t.is_empty() && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0 {
            
            
            list.push(Win { hwnd: h, title: t, class: String::from_utf16_lossy(&c[..n as usize]) });
        }
    }
    true.into()
}

fn windows_list() -> Vec<Win> {
    let mut v: Vec<Win> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn wait_window(secs: u64, f: impl Fn(&Win) -> bool) -> Result<Win> {
    let t = Instant::now();
    while t.elapsed().as_secs() < secs {
        if let Some(w) = windows_list().into_iter().find(|w| f(w)) {
            return Ok(w);
        }
        sleep(20);
    }
    for w in windows_list() {
        println!("  (window there: class={} title={})", w.class, short(&w.title));
    }
    Err(windows::core::Error::new(E_FAIL, "window did not appear"))
}

/// Brings a window to the front the way the e2e helper does.
unsafe fn force(h: HWND) {
    let me = GetCurrentThreadId();
    let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
    if other != me {
        let _ = AttachThreadInput(me, other, true);
    }
    let _ = ShowWindow(h, SW_RESTORE);
    let _ = BringWindowToTop(h);
    let _ = SetForegroundWindow(h);
    if other != me {
        let _ = AttachThreadInput(me, other, false);
    }
}

// ---------- UI Automation ----------

const PATTERNS: [(UIA_PROPERTY_ID, &str); 7] = [
    (UIA_IsInvokePatternAvailablePropertyId, "Invoke"),
    (UIA_IsTogglePatternAvailablePropertyId, "Toggle"),
    (UIA_IsSelectionItemPatternAvailablePropertyId, "Select"),
    (UIA_IsExpandCollapsePatternAvailablePropertyId, "Expand"),
    (UIA_IsValuePatternAvailablePropertyId, "Value"),
    (UIA_IsScrollPatternAvailablePropertyId, "Scroll"),
    (UIA_IsLegacyIAccessiblePatternAvailablePropertyId, "Legacy"),
];

struct Uia {
    a: IUIAutomation,
    cache: IUIAutomationCacheRequest,
}

#[derive(Default, Clone, Copy)]
struct Count {
    nodes: usize,
    press: usize,
    onscreen: usize,
    unnamed: usize,
}

#[derive(Clone)]
struct Item {
    el: IUIAutomationElement,
    kind: i32,
    name: String,
    offscreen: bool,
    patterns: u32,
}

fn pressable_kind(k: i32) -> bool {
    [
        UIA_ButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_EditControlTypeId, UIA_CheckBoxControlTypeId,
        UIA_RadioButtonControlTypeId, UIA_ComboBoxControlTypeId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId,
        UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId, UIA_SplitButtonControlTypeId, UIA_SliderControlTypeId,
        UIA_SpinnerControlTypeId, UIA_DataItemControlTypeId,
    ]
    .iter()
    .any(|c| c.0 == k)
}

/// One flat-list entry, from the cache (or live, property by property).
unsafe fn item(el: IUIAutomationElement, cached: bool) -> Option<Item> {
    let kind = if cached { el.CachedControlType() } else { el.CurrentControlType() }.ok()?.0;
    let name = if cached { el.CachedName() } else { el.CurrentName() }.unwrap_or_default().to_string();
    let _enabled = if cached { el.CachedIsEnabled() } else { el.CurrentIsEnabled() };
    let _rect = if cached { el.CachedBoundingRectangle() } else { el.CurrentBoundingRectangle() };
    let offscreen = if cached { el.CachedIsOffscreen() } else { el.CurrentIsOffscreen() }.map(|b| b.as_bool()).unwrap_or(false);
    let mut patterns = 0;
    for (i, (p, _)) in PATTERNS.iter().enumerate() {
        let v = if cached { el.GetCachedPropertyValue(*p) } else { el.GetCurrentPropertyValue(*p) };
        if v.ok().and_then(|v| bool::try_from(&v).ok()) == Some(true) {
            patterns |= 1 << i;
        }
    }
    let password = if cached { el.CachedIsPassword() } else { el.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(false);
    if patterns & (1 << 4) != 0 && !password {
        let v = if cached { el.GetCachedPropertyValue(UIA_ValueValuePropertyId) } else { el.GetCurrentPropertyValue(UIA_ValueValuePropertyId) };
        let _value = v.ok();
    }
    Some(Item { el, kind, name, offscreen, patterns })
}

fn count(items: &[Item]) -> Count {
    let mut c = Count { nodes: items.len(), ..Default::default() };
    for i in items {
        // Invoke, Toggle, Select, Expand or a pressable kind; plain panes with Legacy or Scroll do not count.
        if pressable_kind(i.kind) || i.patterns & 0b1111 != 0 {
            c.press += 1;
            if !i.offscreen {
                c.onscreen += 1;
                if i.name.trim().is_empty() {
                    c.unnamed += 1;
                }
            }
        }
    }
    c
}

impl Uia {
    unsafe fn new() -> Result<Uia> {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(a2) = a.cast::<IUIAutomation2>() {
            let _ = a2.SetConnectionTimeout(3000);
            let _ = a2.SetTransactionTimeout(5000);
        }
        let cache = a.CreateCacheRequest()?;
        for p in [
            UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_IsEnabledPropertyId, UIA_BoundingRectanglePropertyId,
            UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_ValueValuePropertyId, UIA_AutomationIdPropertyId,
        ] {
            cache.AddProperty(p)?;
        }
        for (p, _) in PATTERNS {
            cache.AddProperty(p)?;
        }
        Ok(Uia { a, cache })
    }

    unsafe fn root(&self, h: HWND) -> Result<IUIAutomationElement> {
        self.a.ElementFromHandle(h)
    }

    unsafe fn find_all(&self, h: HWND, cond: &IUIAutomationCondition) -> Result<Vec<Item>> {
        let all = self.root(h)?.FindAllBuildCache(TreeScope_Subtree, cond, &self.cache)?;
        Ok((0..all.Length()?).filter_map(|i| item(all.GetElement(i).ok()?, true)).collect())
    }

    unsafe fn all(&self, h: HWND) -> Result<Vec<Item>> {
        self.find_all(h, &self.a.ControlViewCondition()?)
    }

    unsafe fn onscreen(&self, h: HWND) -> Result<Vec<Item>> {
        let off = self.a.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let cond = self.a.CreateAndCondition(&self.a.ControlViewCondition()?, &off)?;
        self.find_all(h, &cond)
    }

    unsafe fn pressable(&self, h: HWND) -> Result<Vec<Item>> {
        let yes = |p| self.a.CreatePropertyCondition(p, &VARIANT::from(true));
        let mut any = yes(UIA_IsInvokePatternAvailablePropertyId)?;
        for (p, _) in &PATTERNS[1..5] {
            any = self.a.CreateOrCondition(&any, &yes(*p)?)?;
        }
        let off = self.a.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        self.find_all(h, &self.a.CreateAndCondition(&any, &off)?)
    }

    /// Walks the control view; cached asks for everything of a node in the same step.
    unsafe fn walk(&self, h: HWND, cached: bool, limit: Duration) -> Result<(Vec<Item>, bool)> {
        let w = self.a.ControlViewWalker()?;
        let start = Instant::now();
        let mut out = Vec::new();
        let mut stack = vec![self.root(h)?];
        while let Some(parent) = stack.pop() {
            let mut next = if cached { w.GetFirstChildElementBuildCache(&parent, &self.cache) } else { w.GetFirstChildElement(&parent) };
            while let Ok(el) = next {
                if start.elapsed() > limit || out.len() > 20000 {
                    return Ok((out, false));
                }
                next = if cached { w.GetNextSiblingElementBuildCache(&el, &self.cache) } else { w.GetNextSiblingElement(&el) };
                stack.push(el.clone());
                out.extend(item(el, cached));
            }
        }
        Ok((out, true))
    }

    /// Times each way of getting the flat list of one window: first call, then the median of five.
    unsafe fn measure(&self, label: &str, h: HWND) {
        println!("[{label}] title={}", short(&title(h)));
        println!("| window | way | first ms | warm median ms | nodes | pressable | on screen | unnamed on screen |");
        // The first row pays for whatever the window does when first asked.
        for way in ["findall-onscreen", "findall-pressable-onscreen", "findall-all", "walk-cached", "walk-plain"] {
            let mut times = Vec::new();
            let mut c = Count::default();
            let mut note = "";
            let mut failed = None;
            for _ in 0..6 {
                let t = Instant::now();
                let got = match way {
                    "findall-onscreen" => self.onscreen(h).map(|v| (v, true)),
                    "findall-all" => self.all(h).map(|v| (v, true)),
                    "findall-pressable-onscreen" => self.pressable(h).map(|v| (v, true)),
                    "walk-cached" => self.walk(h, true, Duration::from_secs(12)),
                    _ => self.walk(h, false, Duration::from_secs(12)),
                };
                times.push(ms(t));
                match got {
                    Ok((v, done)) => {
                        c = count(&v);
                        if !done {
                            note = " (cut off)";
                        }
                    }
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
                // Do not spend the whole budget on a slow way.
                if times.iter().sum::<f64>() > 12000.0 {
                    break;
                }
            }
            match failed {
                Some(e) => println!("| {label} | {way} | FAILED after {:.0} ms: {e} |", times.last().unwrap_or(&0.0)),
                None => {
                    let warm = if times.len() > 1 { format!("{:.1}", median(&times[1..])) } else { "-".into() };
                    println!("| {label} | {way}{note} | {:.1} | {warm} | {} | {} | {} | {} |", times[0], c.nodes, c.press, c.onscreen, c.unnamed);
                }
            }
        }
    }

    unsafe fn sample(&self, h: HWND, n: usize) {
        if let Ok(v) = self.onscreen(h) {
            let list: Vec<String> = v
                .iter()
                .filter(|i| pressable_kind(i.kind) || i.patterns & 0b1111 != 0)
                .take(n)
                .map(|i| {
                    let p: Vec<&str> = PATTERNS.iter().enumerate().filter(|(k, _)| i.patterns & (1 << k) != 0 && *k != 6).map(|(_, p)| p.1).collect();
                    format!("{}:'{}'[{}]", i.kind - 50000, short(&i.name), p.join("+"))
                })
                .collect();
            println!("  sample: {}", list.join(" "));
        }
    }

    unsafe fn condition(&self, kind: Option<UIA_CONTROLTYPE_ID>, name: &str) -> Result<IUIAutomationCondition> {
        let n = self.a.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(BSTR::from(name)))?;
        match kind {
            None => Ok(n),
            Some(k) => {
                let k = self.a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(k.0))?;
                self.a.CreateAndCondition(&n, &k)
            }
        }
    }

    unsafe fn find(&self, h: HWND, kind: Option<UIA_CONTROLTYPE_ID>, name: &str) -> Result<IUIAutomationElement> {
        self.root(h)?.FindFirst(TreeScope_Subtree, &self.condition(kind, name)?)
    }

    /// What is on screen, as one string: to see that something changed.
    unsafe fn signature(&self, h: HWND) -> String {
        self.onscreen(h).map(|v| v.iter().map(|i| format!("{}{}", i.kind, i.name)).collect()).unwrap_or_default()
    }

    /// Finds by name, presses through a pattern, and waits until `changed` says the window did.
    unsafe fn press(&self, h: HWND, kind: Option<UIA_CONTROLTYPE_ID>, name: &str, how: &str, changed: &dyn Fn(&IUIAutomationElement) -> bool) {
        let t = Instant::now();
        let el = match self.find(h, kind, name) {
            Ok(e) => e,
            Err(e) => {
                println!("| press | '{name}' | {how} | NOT FOUND ({e}) after {:.1} ms |", ms(t));
                return;
            }
        };
        let find = ms(t);
        let mut before = POINT::default();
        let _ = GetCursorPos(&mut before);
        let t = Instant::now();
        let r = act(&el, how);
        let call = ms(t);
        let mut seen = false;
        while ms(t) < 4000.0 {
            if changed(&el) {
                seen = true;
                break;
            }
            sleep(5);
        }
        let effect = ms(t);
        let mut after = POINT::default();
        let _ = GetCursorPos(&mut after);
        let result = match r {
            Ok(()) => "ok".to_string(),
            Err(e) if e.code().0 == 0 => "PATTERN NOT OFFERED".to_string(),
            Err(e) => format!("error {:08x} {}", e.code().0, e.message()),
        };
        let seen = if seen { format!("changed after {effect:.1} ms") } else { "NO CHANGE SEEN".into() };
        println!("| press | '{}' | {how} | find {find:.1} ms | call {call:.1} ms {result} | {seen} | pointer {} |", short(name), if before == after { "still" } else { "MOVED" });
    }
}

unsafe fn pattern<T: Interface>(el: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Result<T> {
    el.GetCurrentPatternAs::<T>(id)
}

unsafe fn act(el: &IUIAutomationElement, how: &str) -> Result<()> {
    match how.split_once('=').unwrap_or((how, "")) {
        ("Invoke", _) => pattern::<IUIAutomationInvokePattern>(el, UIA_InvokePatternId)?.Invoke(),
        ("Toggle", _) => pattern::<IUIAutomationTogglePattern>(el, UIA_TogglePatternId)?.Toggle(),
        ("Select", _) => pattern::<IUIAutomationSelectionItemPattern>(el, UIA_SelectionItemPatternId)?.Select(),
        ("Expand", _) => pattern::<IUIAutomationExpandCollapsePattern>(el, UIA_ExpandCollapsePatternId)?.Expand(),
        ("Value", v) => pattern::<IUIAutomationValuePattern>(el, UIA_ValuePatternId)?.SetValue(&BSTR::from(v)),
        ("Scroll", _) => {
            let p = pattern::<IUIAutomationScrollPattern>(el, UIA_ScrollPatternId)?;
            let down = p.CurrentVerticalScrollPercent()? < 50.0;
            p.Scroll(ScrollAmount_NoAmount, if down { ScrollAmount_LargeIncrement } else { ScrollAmount_LargeDecrement })
        }
        ("IntoView", _) => pattern::<IUIAutomationScrollItemPattern>(el, UIA_ScrollItemPatternId)?.ScrollIntoView(),
        ("Default", _) => pattern::<IUIAutomationLegacyIAccessiblePattern>(el, UIA_LegacyIAccessiblePatternId)?.DoDefaultAction(),
        _ => Ok(()),
    }
}

fn titled(h: HWND, part: &'static str) -> impl Fn(&IUIAutomationElement) -> bool {
    move |_| title(h).contains(part)
}

unsafe fn first_scrollable(u: &Uia, h: HWND) -> Option<IUIAutomationElement> {
    u.all(h).ok()?.into_iter().find(|i| i.patterns & (1 << 5) != 0).and_then(|i| {
        let p = pattern::<IUIAutomationScrollPattern>(&i.el, UIA_ScrollPatternId).ok()?;
        p.CurrentVerticallyScrollable().ok()?.as_bool().then_some(i.el)
    })
}

unsafe fn scroll_test(u: &Uia, h: HWND) {
    let Some(el) = first_scrollable(u, h) else {
        println!("| scroll | no vertically scrollable element with ScrollPattern |");
        return;
    };
    let Ok(p) = pattern::<IUIAutomationScrollPattern>(&el, UIA_ScrollPatternId) else { return };
    let before = p.CurrentVerticalScrollPercent().unwrap_or(-1.0);
    let t = Instant::now();
    let r = act(&el, "Scroll");
    let call = ms(t);
    let mut now = before;
    while ms(t) < 2000.0 && now == before {
        sleep(5);
        now = p.CurrentVerticalScrollPercent().unwrap_or(-1.0);
    }
    println!("| scroll | ScrollPattern on '{}' | call {call:.1} ms {} | {before:.0}% -> {now:.0}% after {:.1} ms |", short(&el.CurrentName().unwrap_or_default().to_string()), if r.is_ok() { "ok" } else { "error" }, ms(t));
}

// ---------- input ----------

unsafe fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> u32 {
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, mouseData: data as u32, ..Default::default() } } };
    SendInput(&[i], size_of::<INPUT>() as i32)
}

unsafe fn click_at(x: i32, y: i32) -> u32 {
    let _ = SetCursorPos(x, y);
    mouse(MOUSEEVENTF_LEFTDOWN, 0) + mouse(MOUSEEVENTF_LEFTUP, 0)
}

unsafe fn key(vk: VIRTUAL_KEY) {
    for f in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
        let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: f, ..Default::default() } } };
        SendInput(&[i], size_of::<INPUT>() as i32);
    }
}

/// A button that opens a modal dialog, pressed in three ways: does UI Automation still answer?
unsafe fn dialog(u: &Uia, dir: &str) -> Result<()> {
    for way in ["Invoke, waiting for it", "Invoke on a thread of its own", "LegacyIAccessible default action", "posted BM_CLICK", "SendInput click"] {
        let (mut child, w) = powershell_form(dir)?;
        let h = w.hwnd;
        force(h);
        sleep(300);
        let open = u.find(h, None, "Open dialog")?;
        let r = open.CurrentBoundingRectangle()?;
        let t = Instant::now();
        match way {
            "Invoke, waiting for it" => {
                let r = act(&open, "Invoke");
                println!("| dialog | {way} | Invoke returned after {:.0} ms {:?} |", ms(t), r.map_err(|e| e.code()));
            }
            "Invoke on a thread of its own" => {
                let dir_h = h.0 as isize;
                std::thread::spawn(move || {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if let Ok(u) = Uia::new() {
                        let _ = u.find(HWND(dir_h as _), None, "Open dialog").and_then(|e| act(&e, "Invoke"));
                    }
                });
            }
            "LegacyIAccessible default action" => {
                let r = act(&open, "Default");
                println!("| dialog | {way} | returned after {:.0} ms {:?} |", ms(t), r.map_err(|e| e.code()));
            }
            "posted BM_CLICK" => {
                let button = open.CurrentNativeWindowHandle()?;
                let r = PostMessageW(Some(button), BM_CLICK, WPARAM(0), LPARAM(0));
                println!("| dialog | {way} | returned after {:.1} ms {:?} |", ms(t), r.map_err(|e| e.code()));
            }
            _ => {
                click_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            }
        }
        let t = Instant::now();
        match wait_window(8, |w| w.title == "hands dialog") {
            Ok(d) => {
                println!("| dialog | {way} | dialog window seen after {:.0} ms more |", ms(t));
                sleep(300);
                // Somebody who has not pressed anything: a process of its own.
                let _ = Command::new(std::env::current_exe().unwrap()).args(["peek", dir, &(d.hwnd.0 as isize).to_string()]).status();
                let t = Instant::now();
                let n = u.onscreen(d.hwnd).map(|v| v.len());
                println!("| dialog | {way} | read the dialog: {:?} nodes in {:.0} ms |", n.map_err(|e| e.code()), ms(t));
                let t = Instant::now();
                let n = u.onscreen(h).map(|v| v.len());
                println!("| dialog | {way} | read the window behind: {:?} nodes in {:.0} ms |", n.map_err(|e| e.code()), ms(t));
                u.press(d.hwnd, Some(UIA_ButtonControlTypeId), "OK", "Invoke", &|_| !windows_list().iter().any(|w| w.title == "hands dialog"));
                if windows_list().iter().any(|w| w.title == "hands dialog") {
                    force(d.hwnd);
                    let t = Instant::now();
                    key(VK_RETURN);
                    while windows_list().iter().any(|w| w.title == "hands dialog") && ms(t) < 3000.0 {
                        sleep(5);
                    }
                    println!("| dialog | {way} | Enter key closed it: {} after {:.0} ms |", !windows_list().iter().any(|w| w.title == "hands dialog"), ms(t));
                }
            }
            Err(e) => println!("| dialog | {way} | no dialog: {e} |"),
        }
        let _ = child.kill();
        let _ = child.wait();
        sleep(500);
    }
    Ok(())
}

/// A click and a wheel turn at a place, the pointer put back afterwards.
unsafe fn input_test(u: &Uia, h: HWND) {
    force(h);
    sleep(300);
    let place = |name: &str| -> Option<(i32, i32)> {
        let r = u.find(h, None, name).ok()?.CurrentBoundingRectangle().ok()?;
        Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    };
    let _ = SetCursorPos(900, 600);
    let mut calls = Vec::new();
    let mut effects = Vec::new();
    let mut back = 0;
    let Some((x, y)) = place("Press me") else { return };
    for _ in 0..5 {
        let was = title(h);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let t = Instant::now();
        click_at(x, y);
        let _ = SetCursorPos(p.x, p.y);
        calls.push(ms(t));
        while title(h) == was && ms(t) < 2000.0 {
            sleep(1);
        }
        if title(h) != was {
            effects.push(ms(t));
        }
        let mut q = POINT::default();
        let _ = GetCursorPos(&mut q);
        back += (p == q) as u32;
        sleep(600);
    }
    // Put back at once, the click still lands where it was aimed: "effect" counts only real changes.
    println!("| SendInput click | call {:.2} ms | changed {}/5, median {:.1} ms | pointer back {back}/5 |", median(&calls), effects.len(), median(&effects));
    if let Some((x, y)) = place("Things") {
        let list = first_scrollable(u, h);
        let pos = || list.as_ref().and_then(|l| pattern::<IUIAutomationScrollPattern>(l, UIA_ScrollPatternId).ok()).and_then(|p| p.CurrentVerticalScrollPercent().ok()).unwrap_or(-1.0);
        let before = pos();
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let t = Instant::now();
        let _ = SetCursorPos(x, y);
        mouse(MOUSEEVENTF_WHEEL, -360);
        let call = ms(t);
        // Leave the pointer there until the window has taken the wheel.
        while pos() == before && ms(t) < 2000.0 {
            sleep(2);
        }
        let effect = ms(t);
        let _ = SetCursorPos(p.x, p.y);
        println!("| SendInput wheel | call {call:.2} ms | {before:.0}% -> {:.0}% after {effect:.1} ms |", pos());
    }
}

// ---------- sections ----------

fn powershell_form(dir: &str) -> Result<(Child, Win)> {
    let t = Instant::now();
    let child = Command::new("powershell").args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", &format!("{dir}\\form.ps1")]).spawn().map_err(|_| windows::core::Error::from(E_FAIL))?;
    let w = wait_window(30, |w| w.title.starts_with("hands form"))?;
    println!("form up after {:.0} ms", ms(t));
    sleep(1000);
    Ok((child, w))
}

unsafe fn form(u: &Uia, dir: &str) -> Result<()> {
    let (mut child, w) = powershell_form(dir)?;
    let h = w.hwnd;
    force(h);
    u.measure("WinForms", h);
    u.sample(h, 20);
    u.press(h, Some(UIA_ButtonControlTypeId), "Press me", "Invoke", &titled(h, "pressed 1"));
    u.press(h, Some(UIA_ButtonControlTypeId), "Press me", "Invoke", &titled(h, "pressed 2"));
    u.press(h, Some(UIA_CheckBoxControlTypeId), "Agree terms", "Toggle", &titled(h, "check True"));
    u.press(h, Some(UIA_CheckBoxControlTypeId), "Agree terms", "Default", &titled(h, "check False"));
    u.press(h, Some(UIA_RadioButtonControlTypeId), "Choice B", "Select", &titled(h, "radio True"));
    u.press(h, Some(UIA_ComboBoxControlTypeId), "Colour", "Expand", &|e| {
        pattern::<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId).and_then(|p| p.CurrentExpandCollapseState()).map(|s| s == ExpandCollapseState_Expanded).unwrap_or(false)
    });
    u.press(h, None, "Colour", "Value=Green", &|e| pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId).and_then(|p| p.CurrentValue()).map(|v| v == "Green").unwrap_or(false));
    u.press(h, None, "Open", "Invoke", &|_| u.find(h, Some(UIA_ListItemControlTypeId), "Blue").is_ok());
    sleep(200);
    u.press(h, Some(UIA_ListItemControlTypeId), "Blue", "Select", &|e| {
        pattern::<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()).map(|b| b.as_bool()).unwrap_or(true)
    });
    let t = Instant::now();
    let seen = u.onscreen(h).map(|v| v.len());
    println!("| combo | drop-down still open after Select: window reads {:?} controls in {:.0} ms |", seen.map_err(|e| e.code()), ms(t));
    key(VK_ESCAPE);
    sleep(500);
    u.press(h, None, "Search box", "Value=hello there", &titled(h, "typed hello there"));
    u.press(h, Some(UIA_ListItemControlTypeId), "Item 5", "Select", &titled(h, "list Item 5"));
    sleep(300);
    let five = u.find(h, None, "Item 5")?;
    let sel = pattern::<IUIAutomationSelectionItemPattern>(&five, UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()).map(|b| b.as_bool());
    println!("| list | after Select said ok: IsSelected = {sel:?}, title '{}' |", title(h));
    u.press(h, Some(UIA_ListItemControlTypeId), "Item 6", "Default", &titled(h, "list Item 6"));
    u.press(h, Some(UIA_ListItemControlTypeId), "Item 60", "IntoView", &|e| e.CurrentIsOffscreen().map(|b| !b.as_bool()).unwrap_or(false));
    scroll_test(u, h);

    // Is an element still good after the window changed?
    let old = u.find(h, None, "Fresh button")?;
    let press = u.find(h, None, "Press me")?;
    u.press(h, None, "Rebuild", "Invoke", &titled(h, "rebuilt"));
    println!("| stale | replaced control: CurrentName -> {:?}, rect -> {:?} |", old.CurrentName().map(|b| b.to_string()).map_err(|e| e.code()), old.CurrentBoundingRectangle().map(|r| (r.left, r.top, r.right, r.bottom)).map_err(|e| e.code()));
    println!("| stale | replaced control: Invoke -> {:?} |", act(&old, "Invoke").map_err(|e| e.code()));
    println!("| stale | untouched control after the change: CurrentName -> {:?} |", press.CurrentName().map(|b| b.to_string()).map_err(|e| e.code()));
    for (label, n) in [("first control", "Press me"), ("the new one", "Fresh button"), ("one that is gone", "No such thing")] {
        let mut v = Vec::new();
        for _ in 0..7 {
            let t = Instant::now();
            let _ = u.find(h, Some(UIA_ButtonControlTypeId), n);
            v.push(ms(t));
        }
        println!("| find again by kind+name | {label} | median {:.1} ms |", median(&v));
    }

    input_test(u, h);

    let _ = child.kill();
    Ok(())
}

unsafe fn hang(u: &Uia, dir: &str) -> Result<()> {
    let (mut child, w) = powershell_form(dir)?;
    let h = w.hwnd;
    force(h);
    let press = u.find(h, None, "Press me")?;
    u.press(h, None, "Hang a while", "Invoke", &titled(h, "hanging"));
    for (label, which) in [("FindAll on a hung app", 0), ("press on a hung app", 1)] {
        let t = Instant::now();
        let r = if which == 0 { u.all(h).map(|v| v.len()) } else { act(&press, "Invoke").map(|_| 0) };
        println!("| hang | {label} | returned after {:.0} ms: {:?} | title then '{}' |", ms(t), r.map_err(|e| e.code()), short(&title(h)));
    }
    let _ = child.kill();
    Ok(())
}

unsafe fn notepad(u: &Uia, dir: &str) -> Result<()> {
    let file = std::env::temp_dir().join("hands-note.txt");
    let _ = std::fs::write(&file, "one line\r\n".repeat(200));
    let _ = dir;
    let t = Instant::now();
    let _ = Command::new("notepad.exe").arg(&file).spawn();
    let w = wait_window(30, |w| w.title.starts_with("hands-note"))?;
    println!("notepad up after {:.0} ms (class {})", ms(t), w.class);
    sleep(1500);
    force(w.hwnd);
    u.measure("Notepad", w.hwnd);
    u.sample(w.hwnd, 25);
    let h = w.hwnd;
    scroll_test(u, h);
    let items = u.all(h)?;
    if let Some(edit) = items.iter().find(|i| i.patterns & (1 << 4) != 0 && (i.kind == UIA_EditControlTypeId.0 || i.kind == UIA_DocumentControlTypeId.0)) {
        let t = Instant::now();
        let r = act(&edit.el, "Value=typed by automation");
        println!("| press | Notepad text | Value | call {:.1} ms {:?} | title '{}' |", ms(t), r.map_err(|e| e.code()), title(h));
    }
    u.press(h, Some(UIA_MenuItemControlTypeId), "Edit", "Expand", &|_| u.find(h, Some(UIA_MenuItemControlTypeId), "Select All").is_ok() || u.find(h, None, "Paste").is_ok());
    key(VK_ESCAPE);
    sleep(300);
    u.press(h, Some(UIA_MenuItemControlTypeId), "Format", "Expand", &|_| u.find(h, None, "Word Wrap").is_ok() || windows_list().len() > 0 && u.find(h, None, "Font...").is_ok());
    let fonts = || windows_list().into_iter().find(|w| w.title == "Font");
    u.press(h, Some(UIA_MenuItemControlTypeId), "Font...", "Invoke", &|_| fonts().is_some());
    if let Some(d) = fonts() {
        u.measure("Font dialog (Win32)", d.hwnd);
        u.press(d.hwnd, Some(UIA_ButtonControlTypeId), "Cancel", "Invoke", &|_| fonts().is_none());
    }
    Ok(())
}

unsafe fn explorer(u: &Uia, _dir: &str) -> Result<()> {
    let folder = std::env::temp_dir().join("hands-folder");
    for i in 0..60 {
        let _ = std::fs::create_dir_all(folder.join(format!("Folder {i:02}")));
        let _ = std::fs::write(folder.join(format!("File {i:02}.txt")), "x");
    }
    let t = Instant::now();
    let _ = Command::new("explorer.exe").arg(&folder).spawn();
    let w = wait_window(30, |w| w.class == "CabinetWClass")?;
    println!("explorer up after {:.0} ms", ms(t));
    sleep(3000);
    force(w.hwnd);
    let h = w.hwnd;
    u.measure("Explorer", h);
    u.sample(h, 30);
    u.press(h, Some(UIA_ListItemControlTypeId), "Folder 02", "Select", &|e| {
        pattern::<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()).map(|b| b.as_bool()).unwrap_or(false)
    });
    scroll_test(u, h);
    let _ = u.find(h, Some(UIA_ListItemControlTypeId), "Folder 03").and_then(|e| act(&e, "IntoView"));
    u.press(h, Some(UIA_ListItemControlTypeId), "Folder 03", "Invoke", &titled(h, "Folder 03"));
    println!("title now '{}'", title(h));
    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
    Ok(())
}

unsafe fn settings(u: &Uia) -> Result<()> {
    let t = Instant::now();
    ShellExecuteW(None, None, &HSTRING::from("ms-settings:"), None, None, SW_SHOWNORMAL);
    let w = wait_window(40, |w| w.title == "Settings")?;
    println!("settings window after {:.0} ms (class {})", ms(t), w.class);
    let h = w.hwnd;
    let mut last = 0;
    let mut when = 0.0;
    while ms(t) < 15000.0 {
        let n = u.onscreen(h).map(|v| v.len()).unwrap_or(0);
        if n != last {
            last = n;
            when = ms(t);
        }
        sleep(200);
    }
    println!("settings stable with {last} controls after about {when:.0} ms");
    force(h);
    u.measure("Settings", h);
    u.sample(h, 30);
    for name in ["System", "Personalization", "Apps"] {
        let before = u.signature(h);
        let kind = Some(UIA_ListItemControlTypeId);
        let how = u.find(h, kind, name).ok().map(|e| if pattern::<IUIAutomationInvokePattern>(&e, UIA_InvokePatternId).is_ok() { "Invoke" } else { "Select" });
        u.press(h, kind, name, how.unwrap_or("Select"), &|_| u.signature(h) != before);
        let t = Instant::now();
        let (mut last, mut still, mut seen) = (String::new(), 0.0, Vec::new());
        while ms(t) < 8000.0 {
            let now = u.signature(h);
            if now != last {
                still = ms(t);
                seen.push(format!("{} at {:.0} ms", u.onscreen(h).map(|v| v.len()).unwrap_or(0), still));
                last = now;
            }
            sleep(200);
        }
        println!("| settle | after '{name}' the window was still after about {still:.0} ms; controls seen: {} |", seen.join(", "));
    }
    u.measure("Settings (a page)", h);
    scroll_test(u, h);
    Ok(())
}

unsafe fn start_menu(u: &Uia) -> Result<()> {
    let before = GetForegroundWindow();
    let t = Instant::now();
    key(VK_LWIN);
    while GetForegroundWindow() == before && ms(t) < 5000.0 {
        sleep(5);
    }
    println!("start menu foreground changed after {:.0} ms, to '{}'", ms(t), title(GetForegroundWindow()));
    sleep(2500);
    let h = GetForegroundWindow();
    u.measure("Start menu", h);
    u.sample(h, 30);
    for c in "notepad".chars() {
        key(VIRTUAL_KEY(c.to_ascii_uppercase() as u16));
    }
    sleep(2500);
    u.measure("Start search", GetForegroundWindow());
    u.sample(GetForegroundWindow(), 20);
    key(VK_ESCAPE);
    key(VK_ESCAPE);
    Ok(())
}

unsafe fn apps_folder() -> Result<Vec<(String, String)>> {
    let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
    let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut out = Vec::new();
    loop {
        let mut one = [None];
        let mut got = 0;
        items.Next(&mut one, Some(&mut got))?;
        let Some(i) = one[0].take() else { break };
        let name = |kind| -> Result<String> {
            let p: PWSTR = i.GetDisplayName(kind)?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            Ok(s)
        };
        out.push((name(SIGDN_NORMALDISPLAY)?, name(SIGDN_PARENTRELATIVEPARSING)?));
    }
    Ok(out)
}

unsafe fn apps(u: &Uia, dir: &str) -> Result<()> {
    let mut times = Vec::new();
    let mut list = Vec::new();
    for _ in 0..6 {
        let t = Instant::now();
        list = apps_folder()?;
        times.push(ms(t));
    }
    println!("| AppsFolder | {} entries | first {:.0} ms | warm median {:.0} ms |", list.len(), times[0], median(&times[1..]));
    println!("  names: {}", list.iter().map(|a| a.0.as_str()).collect::<Vec<_>>().join("; "));
    for (want, class) in [("Notepad", "Notepad"), ("Character Map", "#32770"), ("Calculator", "ApplicationFrameWindow")] {
        let Some(app) = list.iter().find(|a| a.0 == want) else {
            println!("| start | {want} | not in the list |");
            continue;
        };
        let t = Instant::now();
        let r = ShellExecuteW(None, None, &HSTRING::from(format!("shell:AppsFolder\\{}", app.1)), None, None, SW_SHOWNORMAL);
        let call = ms(t);
        let w = wait_window(20, |w| w.title == want || (w.class == class && want == "Notepad"));
        println!("| start | {want} ({}) | call {call:.0} ms (code {}) | window after {} | foreground: {} |", app.1, r.0 as isize, w.as_ref().map(|_| format!("{:.0} ms", ms(t))).unwrap_or("never".into()), w.as_ref().map(|w| GetForegroundWindow() == w.hwnd).unwrap_or(false));
        if let Ok(w) = w {
            if want == "Character Map" {
                sleep(800);
                u.measure("Character Map (Win32)", w.hwnd);
                u.sample(w.hwnd, 20);
                u.press(w.hwnd, Some(UIA_CheckBoxControlTypeId), "Advanced view", "Toggle", &|_| u.find(w.hwnd, None, "Search for :").is_ok() || u.find(w.hwnd, None, "Search").is_ok());
            }
        }
    }
    // Listing and switching windows.
    let (mut child, _) = powershell_form(dir)?;
    let mut v = Vec::new();
    for _ in 0..7 {
        let t = Instant::now();
        let _ = windows_list();
        v.push(ms(t));
    }
    let all = windows_list();
    println!("| list windows | {} | median {:.2} ms | {} |", all.len(), median(&v), all.iter().map(|w| short(&w.title)).collect::<Vec<_>>().join("; "));
    let targets: Vec<Win> = all.into_iter().filter(|w| w.title.starts_with("hands") || w.title.contains("Notepad") || w.title == "Character Map").collect();
    for plain in [true, false] {
        let (mut ok, mut times, mut n) = (0, Vec::new(), 0);
        for _ in 0..3 {
            for w in &targets {
                n += 1;
                let t = Instant::now();
                if plain {
                    let _ = SetForegroundWindow(w.hwnd);
                } else {
                    force(w.hwnd);
                }
                while GetForegroundWindow() != w.hwnd && ms(t) < 500.0 {
                    sleep(2);
                }
                if GetForegroundWindow() == w.hwnd {
                    ok += 1;
                    times.push(ms(t));
                }
                sleep(100);
            }
        }
        println!("| switch | {} | {ok}/{n} | median {:.1} ms |", if plain { "plain SetForegroundWindow" } else { "with AttachThreadInput" }, median(&times));
    }
    let _ = child.kill();
    Ok(())
}

unsafe fn edge(u: &Uia, url: &str, expect: &str, label: &str, local: bool) -> Result<()> {
    let profile = std::env::temp_dir().join(format!("hands-edge-{label}-{}", std::process::id()));
    let exe = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
    let t = Instant::now();
    Command::new(exe)
        .args([&format!("--user-data-dir={}", profile.display()), "--no-first-run", "--no-default-browser-check", "--disable-sync", "--window-size=1200,760", "--window-position=0,0", url])
        .spawn()
        .map_err(|_| windows::core::Error::from(E_FAIL))?;
    let w = wait_window(45, |w| w.class == "Chrome_WidgetWin_1" && w.title.to_lowercase().contains(expect))?;
    println!("edge window with the page's title after {:.0} ms", ms(t));
    let h = w.hwnd;
    force(h);
    // Let the page finish loading before anything asks for its controls.
    sleep(8000);
    let t = Instant::now();
    let mut last = 0;
    let mut since = 0.0;
    let mut polls = 0;
    while ms(t) < 12000.0 {
        let q = Instant::now();
        let v = u.all(h)?;
        let inside = match v.iter().find(|i| i.kind == UIA_DocumentControlTypeId.0) {
            Some(doc) => doc.el.FindAll(TreeScope_Descendants, &u.a.ControlViewCondition()?)?.Length()? as usize,
            None => 0,
        };
        polls += 1;
        if polls <= 3 {
            println!("| ask {polls} | at {:.0} ms took {:.0} ms | {} nodes, {inside} inside the page |", ms(t) - ms(q), ms(q), v.len());
        }
        if inside != last {
            last = inside;
            since = ms(t);
        }
        if inside > 10 && ms(t) - since > 2000.0 {
            break;
        }
        sleep(50);
    }
    println!("| {label} | page complete ({last} nodes in it) {since:.0} ms after the first question |");
    u.measure(label, h);
    u.sample(h, 30);
    if local {
        u.press(h, Some(UIA_ButtonControlTypeId), "Ask me", "Invoke", &|_| u.find(h, Some(UIA_ButtonControlTypeId), "OK").is_ok());
        u.press(h, Some(UIA_ButtonControlTypeId), "OK", "Invoke", &titled(h, "asked"));
        u.press(h, Some(UIA_ButtonControlTypeId), "Press me", "Invoke", &titled(h, "pressed 1"));
        u.press(h, Some(UIA_ButtonControlTypeId), "Press me", "Invoke", &titled(h, "pressed 2"));
        u.press(h, Some(UIA_CheckBoxControlTypeId), "Agree terms", "Toggle", &|e| {
            pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId).and_then(|p| p.CurrentToggleState()).map(|s| s == ToggleState_On).unwrap_or(false)
        });
        u.press(h, Some(UIA_ButtonControlTypeId), "Counter 0", "Invoke", &|_| u.find(h, None, "Counter 1").is_ok());
        u.press(h, Some(UIA_RadioButtonControlTypeId), "Choice B", "Select", &titled(h, "radio B"));
        u.press(h, Some(UIA_ComboBoxControlTypeId), "Colour", "Value=Green", &titled(h, "colour Green"));
        u.press(h, Some(UIA_ComboBoxControlTypeId), "Colour", "Expand", &|_| u.find(h, Some(UIA_ListItemControlTypeId), "Blue").is_ok());
        u.press(h, Some(UIA_ListItemControlTypeId), "Blue", "Select", &titled(h, "colour Blue"));
        u.press(h, None, "More options", "Expand", &titled(h, "details true"));
        u.press(h, Some(UIA_EditControlTypeId), "Search box", "Value=hello there", &titled(h, "typed hello there"));
        u.press(h, Some(UIA_HyperlinkControlTypeId), "Link number 150", "IntoView", &|e| e.CurrentIsOffscreen().map(|b| !b.as_bool()).unwrap_or(false));
        scroll_test(u, h);
        let press = u.find(h, None, "Press me")?;
        u.press(h, None, "Rebuild", "Invoke", &titled(h, "rebuilt"));
        println!("| stale | Edge, untouched control after a change: {:?} |", press.CurrentName().map(|b| b.to_string()).map_err(|e| e.code()));
        let new = u.find(h, None, "Fresh button")?;
        u.press(h, None, "Rebuild", "Invoke", &|_| true);
        sleep(500);
        println!("| stale | Edge, replaced control: CurrentName -> {:?}; Invoke -> {:?} |", new.CurrentName().map(|b| b.to_string()).map_err(|e| e.code()), act(&new, "Invoke").map_err(|e| e.code()));
        let mut v = Vec::new();
        for _ in 0..7 {
            let t = Instant::now();
            let _ = u.find(h, Some(UIA_ButtonControlTypeId), "Button number 100");
            v.push(ms(t));
        }
        println!("| find again by kind+name | Edge, 200 controls | median {:.1} ms |", median(&v));
    } else {
        scroll_test(u, h);
        // Follow a link of the page by name.
        let link = u.onscreen(h)?.into_iter().filter(|i| i.kind == UIA_HyperlinkControlTypeId.0 && i.name.len() > 12 && !i.name.to_lowercase().contains("skip") && i.el.CurrentBoundingRectangle().map(|r| r.top > 250).unwrap_or(false)).map(|i| i.name).next();
        if let Some(name) = link {
            for (what, n) in [("a link on screen", name.as_str()), ("a name that is not there", "No such thing")] {
                let mut v = Vec::new();
                for _ in 0..5 {
                    let t = Instant::now();
                    let _ = u.find(h, Some(UIA_HyperlinkControlTypeId), n);
                    v.push(ms(t));
                }
                println!("| find again by kind+name | {label}: {what} | median {:.1} ms |", median(&v));
            }
            let was = title(h);
            u.press(h, Some(UIA_HyperlinkControlTypeId), &name, "Invoke", &|_| title(h) != was);
        }
    }
    Ok(())
}

// ---------- capture ----------

unsafe fn gdi_grab(h: HWND, print: bool) -> (bool, i32, i32, usize) {
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    let (w, ht) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(None);
    let mem = CreateCompatibleDC(Some(screen));
    let bmp = CreateCompatibleBitmap(screen, w, ht);
    let old = SelectObject(mem, bmp.into());
    let ok = if print { PrintWindow(h, mem, PRINT_WINDOW_FLAGS(2)).as_bool() } else { BitBlt(mem, 0, 0, w, ht, Some(screen), r.left, r.top, SRCCOPY).is_ok() };
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -ht, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut px = vec![0u32; (w * ht).max(0) as usize];
    SelectObject(mem, old);
    GetDIBits(mem, bmp, 0, ht as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
    let lit = px.iter().filter(|p| **p & 0xffffff != 0).count();
    (ok, w, ht, lit * 100 / px.len().max(1))
}

unsafe fn wgc_grab(h: HWND) -> Result<(i32, i32, usize)> {
    use windows::Graphics::Capture::*;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::*;
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    let mut device = None;
    let mut context = None;
    let mut made = Err(windows::core::Error::from(E_FAIL));
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        made = D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context));
        if made.is_ok() {
            break;
        }
    }
    made?;
    let (device, context) = (device.unwrap(), context.unwrap());
    let winrt: windows::Graphics::DirectX::Direct3D11::IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
    let item: GraphicsCaptureItem = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(h)?;
    let size = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    session.StartCapture()?;
    let t = Instant::now();
    let frame = loop {
        if let Ok(f) = pool.TryGetNextFrame() {
            break f;
        }
        if ms(t) > 2000.0 {
            return Err(windows::core::Error::new(E_FAIL, "no frame in 2 s"));
        }
        sleep(1);
    };
    let texture: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    texture.GetDesc(&mut d);
    d.Usage = D3D11_USAGE_STAGING;
    d.BindFlags = 0;
    d.MiscFlags = 0;
    d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    let mut copy = None;
    device.CreateTexture2D(&d, None, Some(&mut copy))?;
    let copy = copy.unwrap();
    context.CopyResource(&copy, &texture);
    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
    let mut lit = 0usize;
    for y in 0..d.Height as usize {
        let row = std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize) as *const u32, d.Width as usize);
        lit += row.iter().filter(|p| **p & 0xffffff != 0).count();
    }
    context.Unmap(&copy, 0);
    let _ = session.Close();
    let _ = pool.Close();
    Ok((d.Width as i32, d.Height as i32, lit * 100 / (d.Width * d.Height).max(1) as usize))
}

unsafe fn capture(dir: &str) -> Result<()> {
    let (mut child, w) = powershell_form(dir)?;
    let _ = SetWindowPos(w.hwnd, None, 0, 0, 1000, 700, SWP_NOZORDER);
    force(w.hwnd);
    sleep(800);
    for way in ["BitBlt from the screen", "PrintWindow (full content)", "Windows.Graphics.Capture (new session each time)"] {
        let mut v = Vec::new();
        let mut last = String::new();
        for _ in 0..6 {
            let t = Instant::now();
            last = match way {
                "BitBlt from the screen" => format!("{:?}", gdi_grab(w.hwnd, false)),
                "PrintWindow (full content)" => format!("{:?}", gdi_grab(w.hwnd, true)),
                _ => format!("{:?}", wgc_grab(w.hwnd).map_err(|e| e.message())),
            };
            v.push(ms(t));
        }
        println!("| capture | {way} | first {:.1} ms | warm median {:.1} ms | (ok,) width, height, % not black: {last} |", v[0], median(&v[1..]));
    }
    let _ = child.kill();
    Ok(())
}

// ---------- administrator window ----------

/// Runs ourselves again at medium integrity, as an ordinary program of the user would be.
unsafe fn as_medium(args: &str) -> Result<u32> {
    let mut mine = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut mine)?;
    let mut token = HANDLE::default();
    DuplicateTokenEx(mine, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut token)?;
    let mut sid = PSID::default();
    windows::Win32::Security::Authorization::ConvertStringSidToSidW(windows::core::w!("S-1-16-8192"), &mut sid)?;
    let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0x20 } };
    SetTokenInformation(token, TokenIntegrityLevel, &label as *const _ as _, size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid))?;
    let mut line: Vec<u16> = format!("\"{}\" {args}", std::env::current_exe().unwrap().display()).encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESTDHANDLES, hStdOutput: windows::Win32::System::Console::GetStdHandle(windows::Win32::System::Console::STD_OUTPUT_HANDLE)?, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    CreateProcessAsUserW(Some(token), PCWSTR::null(), Some(PWSTR(line.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, PCWSTR::null(), &si, &mut pi)?;
    WaitForSingleObject(pi.hProcess, 60000);
    let mut code = 0;
    GetExitCodeProcess(pi.hProcess, &mut code)?;
    Ok(code)
}

unsafe fn integrity() -> u32 {
    let mut t = HANDLE::default();
    let mut buf = [0u64; 16];
    let mut n = 0;
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() || GetTokenInformation(t, TokenIntegrityLevel, Some(buf.as_mut_ptr() as _), 128, &mut n).is_err() {
        return 0;
    }
    let sid = (*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
    let count = *GetSidSubAuthorityCount(sid);
    *GetSidSubAuthority(sid, count as u32 - 1)
}

unsafe fn elevated(u: &Uia, dir: &str) -> Result<()> {
    println!("our integrity level: {:#x}", integrity());
    let (mut child, w) = powershell_form(dir)?;
    force(w.hwnd);
    sleep(500);
    let r = u.find(w.hwnd, None, "Press me")?.CurrentBoundingRectangle()?;
    let code = as_medium(&format!("probe \"{dir}\" {} {} {}", w.hwnd.0 as isize, (r.left + r.right) / 2, (r.top + r.bottom) / 2));
    println!("probe ended: {:?}; form title now '{}'", code, title(w.hwnd));
    let _ = child.kill();
    Ok(())
}

unsafe fn probe(u: &Uia, h: HWND, x: i32, y: i32) -> Result<()> {
    println!("probe integrity level: {:#x}; foreground is the elevated form: {}", integrity(), GetForegroundWindow() == h);
    let t = Instant::now();
    let v = u.all(h);
    println!("| medium -> high | read tree | {:?} nodes in {:.0} ms |", v.as_ref().map(|v| v.len()).map_err(|e| e.code()), ms(t));
    u.sample(h, 12);
    u.press(h, None, "Press me", "Invoke", &titled(h, "pressed"));
    u.press(h, None, "Search box", "Value=from below", &titled(h, "typed from below"));
    u.press(h, None, "Agree terms", "Toggle", &titled(h, "check True"));
    let was = title(h);
    let sent = click_at(x, y);
    let error = GetLastError();
    sleep(700);
    println!("| medium -> high | SendInput click | events accepted {sent}/2 (last error {}) | window changed: {} |", error.0, title(h) != was);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    println!("| medium -> high | SetCursorPos put the pointer there: {} |", (p.x, p.y) == (x, y));
    let was = title(h);
    key(VK_SPACE);
    sleep(700);
    println!("| medium -> high | SendInput space key | window changed: {} |", title(h) != was);
    println!("| medium -> high | SetForegroundWindow -> {} |", SetForegroundWindow(h).as_bool());
    let posted = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
    println!("| medium -> high | PostMessage -> {:?} |", posted.map_err(|e| e.code()));
    Ok(())
}

pub unsafe fn run(section: &str, dir: &str, args: &[String]) -> Result<()> {
    let u = Uia::new()?;
    let page = format!("file:///{}/page.html", dir.replace('\\', "/"));
    match section {
        "form" => form(&u, dir),
        "notepad" => notepad(&u, dir),
        "explorer" => explorer(&u, dir),
        "settings" => settings(&u),
        "start" => start_menu(&u),
        "apps" => apps(&u, dir),
        "edge-local" => edge(&u, &page, "hands page", "Edge-200", true),
        "edge-wiki" => edge(&u, "https://en.wikipedia.org/wiki/Windows_11", "windows 11", "Edge-Wikipedia", false),
        "edge-issues" => edge(&u, "https://github.com/microsoft/vscode/issues", "issues", "Edge-GitHub-issues", false),
        "capture" => capture(dir),
        "elevated" => elevated(&u, dir),
        "probe" => probe(&u, HWND(args[2].parse::<isize>().unwrap_or(0) as _), args[3].parse().unwrap_or(0), args[4].parse().unwrap_or(0)),
        "dialog" => dialog(&u, dir),
        "peek" => {
            let t = Instant::now();
            let n = u.onscreen(HWND(args[2].parse::<isize>().unwrap_or(0) as _)).map(|v| v.len());
            println!("| dialog | another process reads the dialog: {:?} nodes in {:.0} ms |", n.map_err(|e| e.code()), ms(t));
            Ok(())
        }
        "hang" => hang(&u, dir),
        _ => Ok(()),
    }
}
