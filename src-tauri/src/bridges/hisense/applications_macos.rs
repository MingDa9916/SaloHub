use super::{Application, CACHE};
use base64::{engine::general_purpose::STANDARD, Engine};
use plist::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

pub fn is_app(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        && path.join("Contents/Info.plist").is_file()
}

pub fn scan() -> Vec<Application> {
    let mut roots = vec![
        (PathBuf::from("/Applications"), "已安装应用"),
        (PathBuf::from("/System/Applications"), "系统应用"),
    ];
    if let Some(user_home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push((user_home.join("Applications"), "用户应用"));
        roots.push((
            user_home.join("Library/Application Support/Steam/steamapps/common"),
            "Steam 游戏",
        ));
    }
    let mut applications = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, source) in roots {
        scan_folder(&path, source, 3, &mut seen, &mut applications);
    }
    applications.sort_by_cached_key(|app| app.name.to_lowercase());
    applications
}

fn scan_folder(
    root: &Path,
    source: &str,
    depth: u8,
    seen: &mut BTreeSet<PathBuf>,
    apps: &mut Vec<Application>,
) {
    let Ok(children) = std::fs::read_dir(root) else {
        return;
    };
    for child in children.flatten() {
        let path = child.path();
        if is_app(&path) {
            if let Ok(path) = path.canonicalize() {
                if seen.insert(path.clone()) {
                    if let Some(app) = read_bundle(&path, source) {
                        apps.push(app);
                    }
                }
            }
        } else if depth > 0 && child.file_type().is_ok_and(|kind| kind.is_dir()) {
            scan_folder(&path, source, depth - 1, seen, apps);
        }
    }
}

fn read_bundle(path: &Path, source: &str) -> Option<Application> {
    let contents = path.join("Contents");
    let info = Value::from_file(contents.join("Info.plist")).ok()?;
    let dictionary = info.as_dictionary()?;
    let field = |name| {
        dictionary
            .get(name)
            .and_then(Value::as_string)
            .filter(|s| !s.is_empty())
    };
    let executable = field("CFBundleExecutable")?;
    let name = field("CFBundleDisplayName")
        .or_else(|| field("CFBundleName"))
        .or_else(|| path.file_stem().and_then(|name| name.to_str()))?;
    let logo = field("CFBundleIconFile")
        .filter(|name| !name.contains(['/', '\\']) && !name.starts_with('.'))
        .and_then(|name| {
            let mut icon = contents.join("Resources").join(name);
            if icon.extension().is_none() {
                icon.set_extension("icns");
            }
            icon.to_str().map(str::to_owned).filter(|_| icon.is_file())
        });
    Some(Application {
        name: name.to_owned(),
        process_name: executable.to_owned(),
        path: path.to_str()?.to_owned(),
        source: source.to_owned(),
        launch_id: field("CFBundleIdentifier").map(str::to_owned),
        logo,
    })
}

pub fn launch(path: &str) -> Result<(), String> {
    if !is_app(Path::new(path)) {
        return Err("找不到 macOS 应用，请重新关联 .app 应用".into());
    }
    let status = Command::new("/usr/bin/open")
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("无法打开应用 {}", super::basename(path)))
    }
}

pub fn icons(paths: &[String]) -> BTreeMap<String, String> {
    let requests: Vec<_> = {
        let cache = CACHE.lock();
        let Some((_, apps)) = cache.as_ref() else {
            return BTreeMap::new();
        };
        paths
            .iter()
            .filter_map(|path| {
                let app = apps.iter().find(|app| &app.path == path)?;
                Some((path.clone(), app.logo.clone()?))
            })
            .collect()
    };
    if requests.is_empty() {
        return BTreeMap::new();
    }
    let temp = std::env::temp_dir().join(format!("salohub-icons-{}", uuid::Uuid::new_v4()));
    if std::fs::create_dir(&temp).is_err() {
        return BTreeMap::new();
    }
    let outfile = temp.join("icon.png");
    let mut icons = BTreeMap::new();
    for (path, icon) in requests {
        let output = Command::new("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "48", &icon, "--out"])
            .arg(&outfile)
            .output();
        if output.is_ok_and(|result| result.status.success()) {
            if let Ok(bytes) = std::fs::read(&outfile) {
                icons.insert(
                    path,
                    format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
                );
            }
        }
        let _ = std::fs::remove_file(&outfile);
    }
    let _ = std::fs::remove_dir(&temp);
    icons
}
