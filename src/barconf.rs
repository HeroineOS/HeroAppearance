//! Reading and editing HeroBar's `bar.toml` while keeping its comments and
//! formatting (toml_edit), so GUI edits and hand edits can be mixed.

use std::path::PathBuf;

use toml_edit::{value, Array, DocumentMut, Item, Table};

/// Used when there's no bar.toml yet and `herobar --print-default-config`
/// isn't available.
const FALLBACK: &str = r#"# HeroBar configuration, written by Appearance.

[bar]
position = "top"
height = 34
reserve-space = true
padding = 6
spacing = 4
modules-left = []
modules-center = ["clock"]
modules-right = ["cpu", "memory"]

[style]

[modules.clock]
format = "%a %d %b  %H:%M"
"#;

pub const SECTIONS: [&str; 3] = ["modules-left", "modules-center", "modules-right"];

/// Module kinds that can be added, as (config name, label).
pub const KINDS: [(&str, &str); 14] = [
    ("clock", "Clock"),
    ("cpu", "CPU"),
    ("memory", "Memory"),
    ("battery", "Battery"),
    ("network", "Network"),
    ("volume", "Volume"),
    ("bluetooth", "Bluetooth"),
    ("notifications", "Notifications (history and do-not-disturb)"),
    ("launcher", "Launcher (apps menu)"),
    ("taskbar", "Taskbar (apps and windows)"),
    ("workspaces", "Workspaces"),
    ("spacer", "Spacer (space, line or dots)"),
    ("group", "Group (modules together, or a drawer)"),
    ("custom", "Custom (text or command)"),
];

/// Module keys stored as numbers.
const NUMBER_KEYS: [&str; 7] = ["interval", "max-width", "button-width", "width", "padding", "icon-size", "font-size"];

pub struct BarDoc {
    pub path: PathBuf,
    doc: DocumentMut,
}

/// `$XDG_CONFIG_HOME/hero/bar.toml`, else `~/.config/hero/bar.toml`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("hero").join("bar.toml")
}

impl BarDoc {
    /// The user's bar.toml; if missing or unreadable, HeroBar's commented
    /// default (or a minimal fallback). Nothing is written until an edit.
    pub fn load(path: PathBuf) -> Result<BarDoc, String> {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => std::process::Command::new("herobar")
                .arg("--print-default-config")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .unwrap_or_else(|| FALLBACK.to_owned()),
        };
        let doc = text
            .parse::<DocumentMut>()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(BarDoc { path, doc })
    }

    /// Writes atomically (temp file + rename), so HeroBar's reload never
    /// sees a half-written file.
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, self.doc.to_string())?;
        std::fs::rename(&tmp, &self.path)
    }

    fn table(&mut self, name: &str) -> &mut Table {
        if !self.doc.contains_table(name) {
            self.doc[name] = Item::Table(Table::new());
        }
        self.doc[name].as_table_mut().expect("is a table")
    }

    // --- [bar] -------------------------------------------------------------

    pub fn bar_str(&self, key: &str, default: &str) -> String {
        self.doc
            .get("bar")
            .and_then(|b| b.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_owned()
    }

    pub fn bar_int(&self, key: &str, default: i64) -> i64 {
        self.doc
            .get("bar")
            .and_then(|b| b.get(key))
            .and_then(|v| v.as_integer())
            .unwrap_or(default)
    }

    pub fn bar_bool(&self, key: &str, default: bool) -> bool {
        self.doc
            .get("bar")
            .and_then(|b| b.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }

    pub fn set_bar(&mut self, key: &str, v: impl Into<toml_edit::Value>) {
        self.table("bar")[key] = value(v);
    }

    pub fn section(&self, key: &str) -> Vec<String> {
        self.doc
            .get("bar")
            .and_then(|b| b.get(key))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn set_section(&mut self, key: &str, names: &[String]) {
        let mut a = Array::new();
        for n in names {
            a.push(n.as_str());
        }
        // Keep the comment and spacing around an existing key.
        let bar = self.table("bar");
        match bar.get_mut(key).and_then(|i| i.as_value_mut()) {
            Some(v) => {
                let decor = v.decor().clone();
                *v = toml_edit::Value::Array(a);
                *v.decor_mut() = decor;
            }
            None => bar[key] = value(a),
        }
    }

    // --- [style] -----------------------------------------------------------

    pub fn style(&self, key: &str) -> String {
        self.doc
            .get("style")
            .and_then(|t| t.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned()
    }

    /// Empty removes the override (the theme's value is used).
    pub fn set_style(&mut self, key: &str, v: &str) {
        let t = self.table("style");
        if v.is_empty() {
            t.remove(key);
        } else {
            t[key] = value(v);
        }
    }

    // --- [modules."name"] --------------------------------------------------

    pub fn module_str(&self, name: &str, key: &str) -> String {
        let item = self
            .doc
            .get("modules")
            .and_then(|m| m.get(name))
            .and_then(|t| t.get(key));
        match item {
            Some(i) if i.is_str() => i.as_str().unwrap_or("").to_owned(),
            Some(i) if i.is_integer() => i.as_integer().unwrap_or(0).to_string(),
            Some(i) if i.is_float() => i.as_float().unwrap_or(0.0).to_string(),
            // on-click = { action = "run-command", arg = "..." }
            Some(i) => i
                .get("arg")
                .and_then(|a| a.as_str())
                .unwrap_or("")
                .to_owned(),
            None => String::new(),
        }
    }

    /// Sets a module key; empty removes it. `interval` is stored as a number.
    pub fn set_module(&mut self, name: &str, key: &str, v: &str) {
        let modules = self.table("modules");
        modules.set_implicit(true);
        if !modules.contains_key(name) {
            modules[name] = Item::Table(Table::new());
        }
        let t = modules[name].as_table_mut().expect("module is a table");
        let v = v.trim_end_matches('\n');
        if v.trim().is_empty() && key != "icon" {
            t.remove(key);
        } else if NUMBER_KEYS.contains(&key) {
            match v.trim().parse::<f64>() {
                Ok(n) if n.fract() == 0.0 => t[key] = value(n as i64),
                Ok(n) => t[key] = value(n),
                Err(_) => {}
            }
        } else {
            t[key] = value(v);
        }
    }

    /// Sets a module key to any TOML value (bools, numbers, lists).
    pub fn set_module_value(&mut self, name: &str, key: &str, v: impl Into<toml_edit::Value>) {
        let modules = self.table("modules");
        modules.set_implicit(true);
        if !modules.contains_key(name) {
            modules[name] = Item::Table(Table::new());
        }
        // Keep the comment after an existing value.
        let decor = modules[name].get(key).and_then(|i| i.as_value()).map(|v| v.decor().clone());
        modules[name][key] = value(v);
        if let (Some(d), Some(v)) = (decor, modules[name][key].as_value_mut()) {
            *v.decor_mut() = d;
        }
    }

    /// Removes a module key (the module's default applies).
    pub fn remove_module_key(&mut self, name: &str, key: &str) {
        if let Some(t) = self.doc.get_mut("modules").and_then(|m| m.get_mut(name)).and_then(|t| t.as_table_mut()) {
            t.remove(key);
        }
    }

    fn module_item(&self, name: &str, key: &str) -> Option<&Item> {
        self.doc.get("modules").and_then(|m| m.get(name)).and_then(|t| t.get(key))
    }

    /// The module's `icon`: None if not set (the kind's default applies),
    /// Some("") for no icon.
    pub fn module_icon(&self, name: &str) -> Option<String> {
        self.module_item(name, "icon").and_then(|i| i.as_str()).map(str::to_owned)
    }

    /// True if the module sets `key` (even to "").
    pub fn module_has(&self, name: &str, key: &str) -> bool {
        self.module_item(name, key).is_some()
    }

    /// The taskbar's pinned apps and folders.
    pub fn pinned(&self, name: &str) -> Vec<Pinned> {
        self.module_item(name, "pinned").and_then(|i| i.as_array()).map(from_array).unwrap_or_default()
    }

    pub fn set_pinned(&mut self, name: &str, list: &[Pinned]) {
        self.set_module_value(name, "pinned", to_array(list));
    }

    pub fn module_list(&self, name: &str, key: &str) -> Vec<String> {
        self.module_item(name, key)
            .and_then(|i| i.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    pub fn module_int(&self, name: &str, key: &str, default: i64) -> i64 {
        self.module_item(name, key).and_then(|i| i.as_integer()).unwrap_or(default)
    }

    pub fn module_bool(&self, name: &str, key: &str, default: bool) -> bool {
        self.module_item(name, key).and_then(|i| i.as_bool()).unwrap_or(default)
    }

    /// Every module name in use: in the sections, in groups, or with a
    /// [modules] section.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = SECTIONS.iter().flat_map(|k| self.section(k)).collect();
        if let Some(m) = self.doc.get("modules").and_then(|m| m.as_table_like()) {
            for (name, item) in m.iter() {
                v.push(name.to_owned());
                if let Some(a) = item.get("modules").and_then(|a| a.as_array()) {
                    v.extend(a.iter().filter_map(|x| x.as_str().map(str::to_owned)));
                }
            }
        }
        v
    }

    /// A name for a new module of `kind` that isn't used yet: the kind
    /// itself the first time ("cpu"), then "cpu/2", "cpu/3"... Custom
    /// modules and groups always get a name ("custom/item1", "group/1").
    pub fn new_name(&self, kind: &str) -> String {
        let used = self.names();
        let free = |n: &String| !used.contains(n);
        match kind {
            "custom" => (1..).map(|i| format!("custom/item{i}")).find(free),
            "group" => (1..).map(|i| format!("group/{i}")).find(free),
            k if free(&k.to_owned()) => Some(k.to_owned()),
            k => (2..).map(|i| format!("{k}/{i}")).find(free),
        }
        .expect("unbounded")
    }

    /// Renames a module everywhere: sections, groups' lists, its settings.
    pub fn rename_module(&mut self, old: &str, new: &str) -> Result<(), String> {
        if self.names().iter().any(|n| n == new) {
            return Err(format!("There is already a module called {}", pretty(new)));
        }
        for key in SECTIONS {
            let mut v = self.section(key);
            if v.contains(&old.to_owned()) {
                v.iter_mut().for_each(|n| if n == old { *n = new.to_owned() });
                self.set_section(key, &v);
            }
        }
        for (g, members) in self.groups() {
            if members.iter().any(|m| m == old) {
                let m: Vec<String> = members.iter().map(|m| if m == old { new.to_owned() } else { m.clone() }).collect();
                self.set_module_list(&g, "modules", &m);
            }
        }
        if let Some(m) = self.doc.get_mut("modules").and_then(|m| m.as_table_like_mut()) {
            if let Some(item) = m.remove(old) {
                m.insert(new, item);
            }
        }
        move_label(old, new);
        Ok(())
    }

    /// The groups (names) and their modules.
    pub fn groups(&self) -> Vec<(String, Vec<String>)> {
        let mut v: Vec<(String, Vec<String>)> = Vec::new();
        for name in self.names() {
            if kind_of(&name) == "group" && !v.iter().any(|(g, _)| *g == name) {
                let members = self.module_list(&name, "modules");
                v.push((name, members));
            }
        }
        v
    }

    pub fn set_module_list(&mut self, name: &str, key: &str, items: &[String]) {
        let mut a = Array::new();
        for i in items {
            a.push(i.as_str());
        }
        self.set_module_value(name, key, a);
    }

    // --- [style] numbers ---------------------------------------------------

    pub fn style_int(&self, key: &str) -> Option<i64> {
        self.doc.get("style").and_then(|t| t.get(key)).and_then(|v| v.as_integer())
    }

    /// None removes the key (the default applies).
    pub fn set_style_int(&mut self, key: &str, v: Option<i64>) {
        let t = self.table("style");
        match v {
            Some(v) => t[key] = value(v),
            None => {
                t.remove(key);
            }
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.doc.to_string()
    }
}

/// A pinned app (desktop file name) or a folder (HeroBar's taskbar).
#[derive(Debug, Clone, PartialEq)]
pub enum Pinned {
    App(String),
    Folder { name: String, icon: Option<String>, apps: Vec<Pinned> },
}

fn from_array(a: &Array) -> Vec<Pinned> {
    a.iter()
        .filter_map(|v| match v {
            toml_edit::Value::String(s) => Some(Pinned::App(s.value().clone())),
            toml_edit::Value::InlineTable(t) => Some(Pinned::Folder {
                name: t.get("folder").and_then(|v| v.as_str()).unwrap_or("Folder").to_owned(),
                icon: t.get("icon").and_then(|v| v.as_str()).map(str::to_owned),
                apps: t.get("apps").and_then(|v| v.as_array()).map(from_array).unwrap_or_default(),
            }),
            _ => None,
        })
        .collect()
}

fn to_array(list: &[Pinned]) -> Array {
    let mut a = Array::new();
    for p in list {
        match p {
            Pinned::App(id) => a.push(id.as_str()),
            Pinned::Folder { name, icon, apps } => {
                let mut t = toml_edit::InlineTable::new();
                t.insert("folder", name.as_str().into());
                if let Some(i) = icon {
                    t.insert("icon", i.as_str().into());
                }
                t.insert("apps", toml_edit::Value::Array(to_array(apps)));
                a.push(t);
            }
        }
    }
    a
}

/// The icon of app `id` from its .desktop file (`Icon=`), else `id`.
pub fn app_icon(id: &str) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).into_iter().collect();
    if dirs.is_empty() {
        dirs.extend(home.map(|h| h.join(".local/share")));
    }
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let sys = if sys.is_empty() { "/usr/local/share:/usr/share".to_owned() } else { sys };
    dirs.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    for d in dirs {
        if let Ok(text) = std::fs::read_to_string(d.join("applications").join(format!("{id}.desktop"))) {
            if let Some(icon) = text.lines().find_map(|l| l.strip_prefix("Icon=")) {
                return icon.trim().to_owned();
            }
        }
    }
    id.to_owned()
}

/// A pinned entry: indexes down the folders.
pub type PinPath = Vec<usize>;

/// Every entry, depth first: (path, depth).
pub fn flatten(list: &[Pinned]) -> Vec<(PinPath, usize)> {
    fn walk(list: &[Pinned], path: &mut PinPath, out: &mut Vec<(PinPath, usize)>) {
        for (i, p) in list.iter().enumerate() {
            path.push(i);
            out.push((path.clone(), path.len() - 1));
            if let Pinned::Folder { apps, .. } = p {
                walk(apps, path, out);
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(list, &mut Vec::new(), &mut out);
    out
}

/// The list holding the entry at `path`, and its index there.
pub fn parent_mut<'a>(list: &'a mut Vec<Pinned>, path: &[usize]) -> Option<(&'a mut Vec<Pinned>, usize)> {
    let (&last, folders) = path.split_last()?;
    let mut cur = list;
    for &i in folders {
        cur = match cur.get_mut(i)? {
            Pinned::Folder { apps, .. } => apps,
            Pinned::App(_) => return None,
        };
    }
    (last < cur.len()).then_some((cur, last))
}

pub fn get<'a>(list: &'a [Pinned], path: &[usize]) -> Option<&'a Pinned> {
    let (&last, folders) = path.split_last()?;
    let mut cur = list;
    for &i in folders {
        cur = match cur.get(i)? {
            Pinned::Folder { apps, .. } => apps,
            Pinned::App(_) => return None,
        };
    }
    cur.get(last)
}

static LABELS: std::sync::RwLock<Vec<(String, String)>> = std::sync::RwLock::new(Vec::new());

fn labels_path() -> PathBuf {
    default_path().with_file_name("appearance-labels.toml")
}

/// The name the user gave a module in Appearance (never seen by HeroBar).
pub fn label_of(name: &str) -> Option<String> {
    LABELS.read().ok()?.iter().find(|(n, _)| n == name).map(|(_, l)| l.clone())
}

pub fn load_labels() {
    let doc = std::fs::read_to_string(labels_path()).ok().and_then(|t| t.parse::<DocumentMut>().ok());
    let list = doc
        .map(|d| d.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.to_owned(), s.to_owned()))).collect())
        .unwrap_or_default();
    if let Ok(mut l) = LABELS.write() {
        *l = list;
    }
}

/// Sets (or, when empty, clears) a module's label, and saves them all.
pub fn set_label(name: &str, label: &str) {
    if let Ok(mut l) = LABELS.write() {
        l.retain(|(n, _)| n != name);
        if !label.trim().is_empty() {
            l.push((name.to_owned(), label.to_owned()));
        }
        let mut doc = DocumentMut::new();
        for (n, v) in l.iter() {
            doc[n.as_str()] = value(v.as_str());
        }
        let path = labels_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, doc.to_string());
    }
}

/// A module's label follows it when its name changes.
fn move_label(old: &str, new: &str) {
    if let Some(l) = label_of(old) {
        set_label(old, "");
        set_label(new, &l);
    }
}

/// "custom/menu" → "menu", "cpu" → "CPU", "cpu/2" → "CPU 2",
/// "group/system" → "system".
pub fn pretty(name: &str) -> String {
    if let Some(l) = label_of(name) {
        return l;
    }
    let (kind, rest) = match name.split_once('/') {
        Some((k, r)) => (k, Some(r)),
        None => (name, None),
    };
    if let (Some(r), "custom" | "group") = (rest, kind) {
        return r.to_owned();
    }
    let label = KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        // Without the explanation in parentheses.
        .map(|(_, l)| l.split(" (").next().unwrap_or(l).to_owned())
        .unwrap_or_else(|| kind.to_owned());
    match rest {
        Some(r) => format!("{label} {r}"),
        None => label,
    }
}

/// The icon HeroBar shows for a module when its config doesn't set one
/// (the layout editor shows the clock and taskbar ones too).
pub fn default_icon(kind: &str) -> &'static str {
    match kind {
        "clock" => "clock",
        "cpu" => "cpu",
        "memory" => "memory",
        "battery" => "battery-80",
        "network" => "network-wireless",
        "volume" => "volume-high",
        "bluetooth" => "bluetooth",
        "taskbar" => "app",
        "group" => "apps",
        "launcher" => "cat",
        "notifications" => "bell",
        _ => "",
    }
}

/// The kind of a module name: its part before any "/".
pub fn kind_of(name: &str) -> &str {
    name.split('/').next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> BarDoc {
        BarDoc {
            path: PathBuf::from("/nonexistent"),
            doc: text.parse().unwrap(),
        }
    }

    #[test]
    fn edits_keep_comments() {
        let mut d = doc("# top comment\n[bar]\n# where\nposition = \"top\" # inline\nmodules-left = [\"clock\"] # mine\n");
        d.set_bar("position", "bottom");
        d.set_section("modules-left", &["cpu".into(), "custom/a".into()]);
        d.set_module("custom/a", "text", "Hi");
        d.set_module("custom/a", "interval", "5");
        d.set_style("background", "#112233");
        let t = d.text();
        assert!(
            t.contains("# top comment") && t.contains("# where") && t.contains("# mine"),
            "{t}"
        );
        assert!(t.contains("position = \"bottom\""), "{t}");
        assert!(t.contains("modules-left = [\"cpu\", \"custom/a\"]"), "{t}");
        assert!(
            t.contains("[modules.\"custom/a\"]")
                && t.contains("text = \"Hi\"")
                && t.contains("interval = 5"),
            "{t}"
        );
        assert_eq!(d.module_str("custom/a", "interval"), "5");
        d.set_module("custom/a", "text", "");
        assert!(!d.text().contains("text = \"Hi\""));
    }

    #[test]
    fn reads_action_tables() {
        let d = doc(
            "[modules.\"custom/x\"]\non-click = { action = \"run-command\", arg = \"foot\" }\n",
        );
        assert_eq!(d.module_str("custom/x", "on-click"), "foot");
    }

    #[test]
    fn fallback_parses_and_names() {
        let d = doc(FALLBACK);
        assert_eq!(d.section("modules-center"), ["clock"]);
        assert_eq!(d.new_name("custom"), "custom/item1");
        assert_eq!(d.new_name("clock"), "clock/2");
        assert_eq!(d.new_name("cpu"), "cpu/2");
        assert_eq!(d.new_name("battery"), "battery");
        assert_eq!(d.new_name("group"), "group/1");
        assert_eq!(pretty("custom/menu"), "menu");
        assert_eq!(pretty("cpu"), "CPU");
        assert_eq!(pretty("cpu/2"), "CPU 2");
        assert_eq!(pretty("group/system"), "system");
        assert_eq!(kind_of("spacer/x"), "spacer");
    }

    #[test]
    fn pinned_round_trip() {
        let mut d = doc("[modules.taskbar]\npinned = [\"foot\", { folder = \"Games\", apps = [\"steam\", { folder = \"Emu\", icon = \"x\", apps = [] }] }]\n");
        let p = d.pinned("taskbar");
        assert_eq!(flatten(&p).len(), 4);
        assert!(matches!(get(&p, &[1, 1]), Some(Pinned::Folder { icon: Some(i), .. }) if i == "x"));
        d.set_pinned("taskbar", &p);
        assert_eq!(d.pinned("taskbar"), p);
    }

    #[test]
    fn module_values() {
        let mut d = doc("[modules.taskbar]\npinned = [\"foot\"]\n");
        assert_eq!(d.module_list("taskbar", "pinned"), ["foot"]);
        let mut a = Array::new();
        a.push("foot");
        a.push("firefox-esr");
        d.set_module_value("taskbar", "pinned", a);
        assert!(d.text().contains("[\"foot\", \"firefox-esr\"]"));
        d.set_module_value("taskbar", "fixed-width", true);
        d.set_module("taskbar", "max-width", "400");
        assert_eq!(d.module_list("taskbar", "pinned"), ["foot", "firefox-esr"]);
        assert!(d.module_bool("taskbar", "fixed-width", false));
        assert_eq!(d.module_int("taskbar", "max-width", 600), 400);
        assert_eq!(d.module_icon("cpu"), None);
        d.set_module("cpu", "icon", "");
        assert_eq!(d.module_icon("cpu").as_deref(), Some(""), "empty icon = none, kept");
        d.remove_module_key("cpu", "icon");
        assert_eq!(d.module_icon("cpu"), None);
    }
}
