// Arcade — optimisation par jeu (Windows) et réglages dans les jeux pris en charge
use super::*;

pub(crate) static PC_INFO: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
// Modifications faites pour un jeu (id du jeu, opération) : on les annule quand le jeu se ferme
pub(crate) static UNDO: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());

const HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
const GPU_KEY: &str = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";
const LAYERS_KEY: &str = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const FSO_FLAG: &str = "DISABLEDXMAXIMIZEDWINDOWEDMODE";

// ---------- outils ----------

#[cfg(windows)]
fn run_quiet(prog: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(prog).args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).to_string())
}

#[cfg(not(windows))]
fn run_quiet(_prog: &str, _args: &[&str]) -> Option<String> {
    None
}

fn reg_get(key: &str, name: &str) -> Option<String> {
    reg_values(key, false).into_iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name)).map(|(_, _, v)| v)
}

fn undo_file(dir: &Path) -> PathBuf {
    dir.join("boost-undo.json")
}

// Sauvegarde la liste : si Arcade plante pendant une partie, on remettra tout en ordre au prochain démarrage
fn undo_save(dir: &Path) {
    if let Ok(u) = UNDO.lock() {
        if u.is_empty() {
            let _ = fs::remove_file(undo_file(dir));
        } else {
            let arr: Vec<Value> = u.iter().map(|(id, op)| json!({ "id": id, "op": op })).collect();
            let _ = fs::write(undo_file(dir), Value::Array(arr).to_string());
        }
    }
}

fn active_scheme() -> Option<String> {
    let out = run_quiet("powercfg", &["/getactivescheme"])?;
    let i = out.to_lowercase().find("guid:")?;
    out[i + 5..].split_whitespace().next().map(|s| s.to_lowercase())
}

// ---------- détection du PC ----------

fn gpu_list() -> Vec<String> {
    let out = run_quiet("powershell", &["-NoProfile", "-Command", "Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }"]).unwrap_or_default();
    out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

pub(crate) fn pc_info() -> Value {
    PC_INFO
        .get_or_init(|| {
            let mut sys = sysinfo::System::new();
            sys.refresh_cpu_all();
            sys.refresh_memory();
            let cpu = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
            let threads = sys.cpus().len();
            let cores = sys.physical_core_count().unwrap_or(threads);
            let ram_gb = ((sys.total_memory() as f64) / 1_073_741_824.0).round() as i64;
            let gpus = gpu_list();
            let dedicated = gpus.iter().any(|g| {
                let l = g.to_lowercase();
                ["nvidia", "geforce", "rtx", "gtx", "radeon rx", "radeon pro", "arc a", "arc b"].iter().any(|k| l.contains(k))
            });
            let tier = if !dedicated || ram_gb < 8 {
                "low"
            } else if ram_gb >= 16 {
                "high"
            } else {
                "mid"
            };
            json!({ "ok": true, "cpu": cpu, "cores": cores, "threads": threads, "ramGb": ram_gb, "gpus": gpus, "dedicated": dedicated, "tier": tier })
        })
        .clone()
}

// ---------- optimisation au lancement d'un jeu ----------

#[cfg(windows)]
fn tweak_reg(id: &str, key: &str, name: &str, make: impl Fn(Option<&str>) -> Option<String>) {
    let old = reg_get(key, name);
    let new = match make(old.as_deref()) {
        Some(n) => n,
        None => return,
    };
    if run_quiet("reg", &["add", key, "/v", name, "/t", "REG_SZ", "/d", new.as_str(), "/f"]).is_none() {
        return;
    }
    if let Ok(mut u) = UNDO.lock() {
        u.push((id.to_string(), json!({ "t": "reg", "key": key, "name": name, "old": old })));
    }
}

#[cfg(windows)]
fn power_boost(id: &str) {
    let cur = match active_scheme() {
        Some(c) => c,
        None => return,
    };
    if cur == HIGH_PERF {
        return;
    }
    if let Ok(u) = UNDO.lock() {
        if u.iter().any(|(_, op)| op["t"] == "power") {
            return;
        }
    }
    let _ = run_quiet("powercfg", &["/setactive", HIGH_PERF]);
    if active_scheme().as_deref() == Some(HIGH_PERF) {
        if let Ok(mut u) = UNDO.lock() {
            u.push((id.to_string(), json!({ "t": "power", "guid": cur })));
        }
    }
}

// Appelée juste avant le lancement : pas de droits administrateur nécessaires (tout se passe dans ta session)
pub(crate) fn boost_apply(dir: &Path, id: &str, g: &Obj) {
    #[cfg(windows)]
    {
        let t = g.get("target").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let p = Path::new(&t);
        let is_exe = !is_uri(&t) && p.is_file() && p.extension().map(|e| e.to_string_lossy().to_lowercase() == "exe").unwrap_or(false);
        if is_exe {
            tweak_reg(id, GPU_KEY, &t, |_| Some("GpuPreference=2;".to_string()));
            tweak_reg(id, LAYERS_KEY, &t, |old| match old {
                Some(o) if o.contains(FSO_FLAG) => None,
                Some(o) => Some(format!("{} {}", o.trim(), FSO_FLAG)),
                None => Some(format!("~ {}", FSO_FLAG)),
            });
        }
        power_boost(id);
        undo_save(dir);
        log(dir, &format!("Optimisation appliquée au jeu {}", id));
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, id, g);
    }
}

// Priorité processeur élevée (uniquement quand Arcade connaît le processus du jeu)
pub(crate) fn boost_priority(pid: u32) {
    #[cfg(windows)]
    {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let cmd = format!("try {{ (Get-Process -Id {}).PriorityClass = 'High' }} catch {{}}", pid);
            let _ = run_quiet("powershell", &["-NoProfile", "-Command", cmd.as_str()]);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}

fn undo_op(op: &Value) {
    match op["t"].as_str().unwrap_or("") {
        "reg" => {
            let key = op["key"].as_str().unwrap_or("");
            let name = op["name"].as_str().unwrap_or("");
            if key.is_empty() || name.is_empty() {
                return;
            }
            match op["old"].as_str() {
                Some(old) => {
                    let _ = run_quiet("reg", &["add", key, "/v", name, "/t", "REG_SZ", "/d", old, "/f"]);
                }
                None => {
                    let _ = run_quiet("reg", &["delete", key, "/v", name, "/f"]);
                }
            }
        }
        "power" => {
            if let Some(g) = op["guid"].as_str() {
                let _ = run_quiet("powercfg", &["/setactive", g]);
            }
        }
        _ => {}
    }
}

// Remet les réglages d'origine pour ce jeu (le plan d'alimentation n'est rétabli que quand plus aucun jeu optimisé ne tourne)
pub(crate) fn boost_restore(dir: &Path, id: &str) {
    let mine: Vec<Value> = {
        let mut u = match UNDO.lock() {
            Ok(u) => u,
            Err(_) => return,
        };
        let mut keep: Vec<(String, Value)> = vec![];
        let mut mine: Vec<Value> = vec![];
        for (gid, op) in u.drain(..) {
            if gid == id {
                mine.push(op);
            } else {
                keep.push((gid, op));
            }
        }
        let other = keep.first().map(|(g, _)| g.clone());
        let mut rest: Vec<Value> = vec![];
        for op in mine {
            if op["t"] == "power" {
                if let Some(o) = &other {
                    keep.push((o.clone(), op));
                    continue;
                }
            }
            rest.push(op);
        }
        *u = keep;
        rest
    };
    for op in mine.iter().rev() {
        undo_op(op);
    }
    undo_save(dir);
}

// Au démarrage d'Arcade : si une session précédente s'est arrêtée brutalement, on annule ce qui restait
pub(crate) fn boost_restore_leftover(dir: &Path) {
    let txt = match fs::read_to_string(undo_file(dir)) {
        Ok(t) => t,
        Err(_) => return,
    };
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&txt) {
        for e in arr.iter().rev() {
            undo_op(&e["op"]);
        }
        log(dir, "Optimisations d'une session précédente annulées");
    }
    let _ = fs::remove_file(undo_file(dir));
}

// ---------- réglages dans les jeux ----------

struct Setting {
    key: &'static str,
    label: &'static str,
    // performance, équilibré, qualité
    vals: [&'static str; 3],
}

const MINECRAFT: &[Setting] = &[
    Setting { key: "renderDistance", label: "Distance d'affichage", vals: ["8", "12", "16"] },
    Setting { key: "simulationDistance", label: "Distance de simulation", vals: ["6", "10", "12"] },
    Setting { key: "graphicsMode", label: "Graphismes (0 rapide, 1 détaillé)", vals: ["0", "1", "1"] },
    Setting { key: "maxFps", label: "Images par seconde max", vals: ["260", "144", "120"] },
    Setting { key: "enableVsync", label: "Synchronisation verticale", vals: ["false", "false", "true"] },
    Setting { key: "particles", label: "Particules (0 toutes, 2 minimum)", vals: ["2", "1", "0"] },
    Setting { key: "entityShadows", label: "Ombres des entités", vals: ["false", "true", "true"] },
    Setting { key: "ao", label: "Lumière douce", vals: ["false", "true", "true"] },
    Setting { key: "biomeBlendRadius", label: "Fondu des biomes", vals: ["1", "2", "3"] },
    Setting { key: "mipmapLevels", label: "Niveaux de mipmap", vals: ["2", "4", "4"] },
    Setting { key: "entityDistanceScaling", label: "Distance des entités", vals: ["0.75", "1.0", "1.0"] },
];

const FORTNITE: &[Setting] = &[
    Setting { key: "sg.ViewDistanceQuality", label: "Distance d'affichage", vals: ["1", "2", "3"] },
    Setting { key: "sg.ShadowQuality", label: "Ombres", vals: ["0", "1", "2"] },
    Setting { key: "sg.AntiAliasingQuality", label: "Anticrénelage", vals: ["0", "1", "2"] },
    Setting { key: "sg.TextureQuality", label: "Textures", vals: ["1", "2", "3"] },
    Setting { key: "sg.EffectsQuality", label: "Effets", vals: ["0", "1", "2"] },
    Setting { key: "sg.PostProcessQuality", label: "Post-traitement", vals: ["0", "1", "2"] },
    Setting { key: "sg.FoliageQuality", label: "Végétation", vals: ["0", "1", "2"] },
    Setting { key: "bUseVSync", label: "Synchronisation verticale", vals: ["False", "False", "False"] },
];

fn cfg_kind(name: &str) -> Option<(&'static str, &'static str, PathBuf, char)> {
    let n = name.to_lowercase();
    if n.contains("minecraft") {
        let p = PathBuf::from(std::env::var_os("APPDATA")?).join(".minecraft").join("options.txt");
        return Some(("Minecraft", "minecraft", p, ':'));
    }
    if n.contains("fortnite") {
        let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"FortniteGame\Saved\Config\WindowsClient\GameUserSettings.ini");
        return Some(("Fortnite", "fortnite", p, '='));
    }
    None
}

fn settings_of(kind: &str) -> &'static [Setting] {
    if kind == "minecraft" {
        MINECRAFT
    } else {
        FORTNITE
    }
}

fn preset_index(p: &str) -> usize {
    match p {
        "perf" => 0,
        "quality" => 2,
        _ => 1,
    }
}

// Valeur actuelle d'une clé « clé<sep>valeur » (toutes sections confondues, première occurrence)
fn kv_get(text: &str, key: &str, sep: char) -> Option<String> {
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(sep) {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

// Remplace la valeur de chaque clé déjà présente (on n'en ajoute jamais) en gardant le reste du fichier tel quel
fn kv_set(text: &str, changes: &[(&str, String)], sep: char) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    for raw in text.split_inclusive('\n') {
        let body = raw.trim_end_matches(|c| c == '\r' || c == '\n');
        let eol = &raw[body.len()..];
        let mut done = false;
        if let Some((k, _)) = body.split_once(sep) {
            for (ck, cv) in changes {
                if k.trim().eq_ignore_ascii_case(ck) {
                    out.push_str(&format!("{}{}{}{}", k, sep, cv, eol));
                    done = true;
                    break;
                }
            }
        }
        if !done {
            out.push_str(raw);
        }
    }
    out
}

fn same_value(cur: &str, rec: &str) -> bool {
    if cur.eq_ignore_ascii_case(rec) {
        return true;
    }
    match (cur.parse::<f64>(), rec.parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() < 0.001,
        _ => false,
    }
}

fn backup_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(".arcade-backup");
    PathBuf::from(s)
}

// action : read / apply / restore
pub(crate) fn game_cfg(name: &str, running: bool, action: &str, preset: &str) -> Value {
    let (title, kind, path, sep) = match cfg_kind(name) {
        Some(x) => x,
        None => return json!({ "ok": true, "supported": false }),
    };
    let info = pc_info();
    let tier = info["tier"].as_str().unwrap_or("mid").to_string();
    let backup = backup_path(&path);
    let has_backup = backup.is_file();
    if !path.is_file() {
        return json!({ "ok": true, "supported": true, "game": title, "found": false, "path": path.to_string_lossy() });
    }
    if action == "restore" || action == "apply" {
        if running {
            return json!({ "ok": false, "error": "Ferme d'abord le jeu : il réécrit ses réglages en quittant." });
        }
    }
    if action == "restore" {
        if !has_backup {
            return json!({ "ok": false, "error": "Aucune sauvegarde à restaurer." });
        }
        return match fs::copy(&backup, &path) {
            Ok(_) => json!({ "ok": true, "restored": true }),
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        };
    }
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };
    let idx = preset_index(preset);
    let list = settings_of(kind);
    let mut items: Vec<Value> = vec![];
    let mut changes: Vec<(&str, String)> = vec![];
    for s in list {
        if let Some(cur) = kv_get(&text, s.key, sep) {
            let rec = s.vals[idx];
            let diff = !same_value(&cur, rec);
            items.push(json!({ "key": s.key, "label": s.label, "cur": cur, "rec": rec, "diff": diff }));
            if diff {
                changes.push((s.key, rec.to_string()));
            }
        }
    }
    if action == "apply" {
        if changes.is_empty() {
            return json!({ "ok": true, "applied": 0 });
        }
        // une seule sauvegarde : celle de tes réglages d'origine
        if !has_backup {
            if let Err(e) = fs::copy(&path, &backup) {
                return json!({ "ok": false, "error": format!("Sauvegarde impossible : {}", e) });
            }
        }
        let new = kv_set(&text, &changes, sep);
        return match fs::write(&path, new) {
            Ok(_) => json!({ "ok": true, "applied": changes.len() }),
            Err(e) => json!({ "ok": false, "error": format!("Écriture impossible (fichier en lecture seule ?) : {}", e) }),
        };
    }
    json!({ "ok": true, "supported": true, "game": title, "found": true, "items": items, "hasBackup": has_backup, "tier": tier, "preset": preset })
}
