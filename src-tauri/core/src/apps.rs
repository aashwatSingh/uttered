//! Which kind of app the text is going to.
use crate::desktop::{FrontApp, PasteKeys, PasteOptions};
use crate::model::{AppOverride, Category};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    App,
    Browser,
    Terminal,
    /// Remote desktop and virtual machines.
    Remote,
}

/// What is known about an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    pub category: Category,
    pub terminal: bool,
    pub remote: bool,
    pub keys: PasteKeys,
}

impl Known {
    pub(crate) fn paste_options(&self, restore: bool) -> PasteOptions {
        PasteOptions { keys: self.keys, restore, remote: self.remote }
    }
}

use Category::*;
use Kind::*;

/// Program name on Windows (without `.exe`) or window class on Linux, all in lower case.
#[rustfmt::skip]
const APPS: &[(&str, &str, Category, Kind)] = &[
    // Chats with people
    ("whatsapp", "WhatsApp", Personal, App), ("whatsapp.root", "WhatsApp", Personal, App),
    ("telegram", "Telegram", Personal, App), ("telegramdesktop", "Telegram", Personal, App),
    ("signal", "Signal", Personal, App), ("discord", "Discord", Personal, App),
    ("messenger", "Messenger", Personal, App), ("viber", "Viber", Personal, App),
    ("wechat", "WeChat", Personal, App), ("weixin", "WeChat", Personal, App), ("line", "LINE", Personal, App),
    ("element", "Element", Personal, App), ("phoneexperiencehost", "Phone Link", Personal, App),
    // Work
    ("slack", "Slack", Work, App), ("ms-teams", "Teams", Work, App), ("teams", "Teams", Work, App),
    ("msteams", "Teams", Work, App), ("zoom", "Zoom", Work, App), ("webex", "Webex", Work, App),
    ("winword", "Word", Work, App), ("powerpnt", "PowerPoint", Work, App), ("excel", "Excel", Work, App),
    ("onenote", "OneNote", Work, App), ("notion", "Notion", Work, App), ("linear", "Linear", Work, App),
    ("figma", "Figma", Work, App), ("soffice", "LibreOffice", Work, App), ("soffice.bin", "LibreOffice", Work, App),
    ("libreoffice-writer", "LibreOffice", Work, App), ("clickup", "ClickUp", Work, App), ("asana", "Asana", Work, App),
    // Mail
    ("outlook", "Outlook", Email, App), ("olk", "Outlook", Email, App), ("hxoutlook", "Mail", Email, App),
    ("thunderbird", "Thunderbird", Email, App), ("mailspring", "Mailspring", Email, App), ("evolution", "Evolution", Email, App),
    ("superhuman", "Superhuman", Email, App),
    // Code
    ("code", "VS Code", Code, App), ("code - insiders", "VS Code", Code, App), ("vscodium", "VSCodium", Code, App),
    ("cursor", "Cursor", Code, App), ("windsurf", "Windsurf", Code, App), ("zed", "Zed", Code, App),
    ("devenv", "Visual Studio", Code, App), ("idea64", "IntelliJ IDEA", Code, App), ("pycharm64", "PyCharm", Code, App),
    ("webstorm64", "WebStorm", Code, App), ("rider64", "Rider", Code, App), ("clion64", "CLion", Code, App),
    ("goland64", "GoLand", Code, App), ("phpstorm64", "PhpStorm", Code, App), ("rustrover64", "RustRover", Code, App),
    ("studio64", "Android Studio", Code, App), ("sublime_text", "Sublime Text", Code, App), ("notepad++", "Notepad++", Code, App),
    ("gvim", "Vim", Code, App), ("emacs", "Emacs", Code, App),
    // Terminals
    ("windowsterminal", "Windows Terminal", Code, Terminal), ("windowsterminalpreview", "Windows Terminal", Code, Terminal),
    ("openconsole", "Console", Code, Terminal), ("conhost", "Console", Code, Terminal), ("cmd", "Command Prompt", Code, Terminal),
    ("powershell", "PowerShell", Code, Terminal), ("pwsh", "PowerShell", Code, Terminal), ("wsl", "WSL", Code, Terminal),
    ("mintty", "Git Bash", Code, Terminal), ("putty", "PuTTY", Code, Terminal), ("kitty", "kitty", Code, Terminal),
    ("alacritty", "Alacritty", Code, Terminal), ("wezterm-gui", "WezTerm", Code, Terminal), ("wezterm", "WezTerm", Code, Terminal),
    ("org.wezfurlong.wezterm", "WezTerm", Code, Terminal), ("conemu64", "ConEmu", Code, Terminal), ("conemu", "ConEmu", Code, Terminal),
    ("hyper", "Hyper", Code, Terminal), ("tabby", "Tabby", Code, Terminal), ("warp", "Warp", Code, Terminal),
    ("mobaxterm", "MobaXterm", Code, Terminal), ("xterm", "XTerm", Code, Terminal), ("uxterm", "XTerm", Code, Terminal),
    ("urxvt", "urxvt", Code, Terminal), ("gnome-terminal", "Terminal", Code, Terminal), ("gnome-terminal-server", "Terminal", Code, Terminal),
    ("konsole", "Konsole", Code, Terminal), ("xfce4-terminal", "Terminal", Code, Terminal), ("tilix", "Tilix", Code, Terminal),
    ("terminator", "Terminator", Code, Terminal), ("ghostty", "Ghostty", Code, Terminal), ("com.mitchellh.ghostty", "Ghostty", Code, Terminal),
    ("foot", "foot", Code, Terminal), ("st", "st", Code, Terminal), ("st-256color", "st", Code, Terminal),
    // Browsers
    ("chrome", "Chrome", Other, Browser), ("google-chrome", "Chrome", Other, Browser), ("msedge", "Edge", Other, Browser),
    ("microsoft-edge", "Edge", Other, Browser), ("firefox", "Firefox", Other, Browser), ("brave", "Brave", Other, Browser),
    ("brave-browser", "Brave", Other, Browser), ("opera", "Opera", Other, Browser), ("vivaldi", "Vivaldi", Other, Browser),
    ("arc", "Arc", Other, Browser), ("chromium", "Chromium", Other, Browser), ("chromium-browser", "Chromium", Other, Browser),
    ("zen", "Zen", Other, Browser), ("librewolf", "LibreWolf", Other, Browser),
    // Far away
    ("mstsc", "Remote Desktop", Other, Remote), ("msrdc", "Remote Desktop", Other, Remote), ("vmconnect", "Hyper-V", Other, Remote),
    ("vmware", "VMware", Other, Remote), ("vmware-vmx", "VMware", Other, Remote), ("virtualboxvm", "VirtualBox", Other, Remote),
    ("wfica32", "Citrix", Other, Remote), ("cdviewer", "Citrix", Other, Remote), ("anydesk", "AnyDesk", Other, Remote),
    ("teamviewer", "TeamViewer", Other, Remote), ("parsecd", "Parsec", Other, Remote), ("org.remmina.remmina", "Remmina", Other, Remote),
    ("remmina", "Remmina", Other, Remote), ("vncviewer", "VNC", Other, Remote),
    // Nothing special, but with a proper name
    ("notepad", "Notepad", Other, App), ("wordpad", "WordPad", Other, App), ("obsidian", "Obsidian", Other, App),
    ("explorer", "File Explorer", Other, App), ("uttered", "Uttered", Other, App), ("chatgpt", "ChatGPT", Other, App),
    ("claude", "Claude", Other, App),
];

/// Web apps by the end of the tab's title, before the browser's own name.
#[rustfmt::skip]
const SITES: &[(&str, Category)] = &[
    ("gmail", Email), ("outlook", Email), ("proton mail", Email), ("yahoo mail", Email), ("fastmail", Email), ("superhuman", Email),
    ("whatsapp", Personal), ("messenger", Personal), ("telegram web", Personal), ("instagram", Personal), ("facebook", Personal),
    ("discord", Personal), ("reddit", Personal), ("x", Personal),
    ("slack", Work), ("microsoft teams", Work), ("google docs", Work), ("google slides", Work), ("google sheets", Work),
    ("notion", Work), ("linkedin", Work), ("jira", Work), ("confluence", Work), ("asana", Work), ("linear", Work), ("google chat", Work),
    ("codesandbox", Code), ("stackblitz", Code), ("colab", Code), ("github.dev", Code),
];

pub fn look_up(front: &FrontApp, overrides: &[AppOverride]) -> Known {
    let row = APPS.iter().find(|r| r.0 == front.id);
    let name = match row {
        Some(r) => r.1.to_string(),
        None => pretty(&front.id),
    };
    let kind = if front.console { Terminal } else { row.map_or(App, |r| r.3) };
    let mut category = if front.console { Code } else { row.map_or(Other, |r| r.2) };
    if kind == Browser {
        category = site(&front.title).unwrap_or(Other);
    }
    if let Some(o) = overrides.iter().find(|o| {
        let app = o.app.trim();
        app.eq_ignore_ascii_case(&name)
            || app.eq_ignore_ascii_case(&front.id)
            || app.to_ascii_lowercase().strip_suffix(".exe") == Some(&front.id)
    }) {
        category = o.category;
    }
    let keys = match front.id.as_str() {
        _ if front.console => PasteKeys::ConsoleMenu,
        "xterm" | "uxterm" | "urxvt" | "mintty" | "putty" | "conemu" | "conemu64" | "mobaxterm" => {
            PasteKeys::ShiftInsert
        }
        "alacritty" | "wezterm" | "wezterm-gui" | "hyper" | "tabby" | "kitty" => PasteKeys::CtrlShiftV,
        // Windows consoles take Ctrl+V; terminals on Linux pass it to the program inside.
        _ if kind == Terminal && !cfg!(windows) => PasteKeys::CtrlShiftV,
        _ => PasteKeys::CtrlV,
    };
    Known { name, category, terminal: kind == Terminal, remote: kind == Remote, keys }
}

/// Looks for a web app in the last parts of a tab title such as
/// `Inbox (3) - me@example.com - Gmail - Google Chrome`.
fn site(title: &str) -> Option<Category> {
    let title = title.replace(['\u{2013}', '\u{2014}', '|', '\u{b7}'], "-");
    let parts: Vec<String> = title
        .split(" - ")
        .map(|p| p.trim().trim_start_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .collect();
    // A page can be called just "WhatsApp" or "(2) Slack".
    let clean = |p: &str| p.rsplit(") ").next().unwrap_or(p).to_string();
    parts
        .iter()
        .rev()
        .take(3)
        .chain(parts.first())
        .find_map(|p| SITES.iter().find(|(s, _)| clean(p) == *s).map(|(_, c)| *c))
}

fn pretty(id: &str) -> String {
    let base = id.rsplit('.').next().unwrap_or(id);
    let mut chars = base.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => "Unknown app".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(id: &str, title: &str) -> Known {
        look_up(&FrontApp { id: id.into(), title: title.into(), ..Default::default() }, &[])
    }

    #[test]
    fn ids_are_lower_case_and_unique() {
        for (i, r) in APPS.iter().enumerate() {
            assert_eq!(r.0, r.0.to_lowercase());
            assert!(!APPS[..i].iter().any(|o| o.0 == r.0), "{} twice", r.0);
        }
    }

    #[test]
    fn apps_and_web_apps() {
        assert_eq!(known("slack", "").category, Work);
        assert_eq!(known("outlook", "").category, Email);
        assert_eq!(known("code", "").category, Code);
        assert_eq!(known("chrome", "Inbox (3) - me@example.com - Gmail - Google Chrome").category, Email);
        assert_eq!(known("msedge", "(2) WhatsApp - Personal - Microsoft\u{200b} Edge").category, Personal);
        assert_eq!(known("firefox", "Plan \u{2013} Google Docs \u{2014} Mozilla Firefox").category, Work);
        assert_eq!(known("chrome", "How to leave Gmail behind - Blog - Google Chrome").category, Other);
        assert_eq!(known("something", "").category, Other);
        assert_eq!(known("something", "").name, "Something");
        assert_eq!(known("org.gnome.texteditor", "").name, "Texteditor");
    }

    #[test]
    fn the_persons_choice_wins() {
        let front = FrontApp { id: "notepad".into(), ..Default::default() };
        for app in ["Notepad", "notepad.exe", "NOTEPAD"] {
            let o = [AppOverride { app: app.into(), category: Code }];
            assert_eq!(look_up(&front, &o).category, Code, "{app}");
        }
    }

    /// Windows reports a console under the name of the program that runs in it.
    #[test]
    fn a_console_is_a_terminal_whatever_runs_in_it() {
        for id in ["ubuntu", "python", "ssh", "bash", "node", "cmd", ""] {
            let front = FrontApp { id: id.into(), console: true, ..Default::default() };
            let k = look_up(&front, &[]);
            assert!(k.terminal, "{id}");
            assert_eq!((k.category, k.keys), (Code, PasteKeys::ConsoleMenu), "{id}");
            // Choosing another style does not make line breaks safe.
            let o = [AppOverride { app: id.into(), category: Personal }];
            assert!(look_up(&front, &o).terminal, "{id}");
        }
    }

    #[test]
    fn terminals_and_remote_desktops() {
        assert!(known("windowsterminal", "").terminal);
        assert_eq!(known("xterm", "").keys, PasteKeys::ShiftInsert);
        assert_eq!(known("putty", "").keys, PasteKeys::ShiftInsert);
        assert_eq!(known("notepad", "").keys, PasteKeys::CtrlV);
        assert!(known("mstsc", "").remote);
    }
}
