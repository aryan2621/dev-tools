use crate::db;
use std::path::PathBuf;
use std::process::Command;

const LABEL: &str = "com.mailbox.sender";

fn plist_path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("Library/LaunchAgents/{LABEL}.plist"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plist(exe: &str, log: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{LABEL}</string>\n<key>ProgramArguments</key><array><string>{}</string><string>--send-due</string></array>\n<key>StartInterval</key><integer>60</integer>\n<key>RunAtLoad</key><false/>\n<key>StandardErrorPath</key><string>{}</string>\n</dict></plist>\n",
        xml_escape(exe),
        xml_escape(log)
    )
}

fn launchctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("launchctl").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn domain() -> Result<String, String> {
    let out = Command::new("id").arg("-u").output().map_err(|e| e.to_string())?;
    Ok(format!("gui/{}", String::from_utf8_lossy(&out.stdout).trim()))
}

pub fn status() -> bool {
    plist_path().exists()
}

pub fn exe_path() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

pub fn enable() -> Result<(), String> {
    let path = plist_path();
    let log = db::data_dir().join("sender.log");
    std::fs::create_dir_all(path.parent().ok_or("no home")?).map_err(|e| e.to_string())?;
    std::fs::write(&path, plist(&exe_path()?, &log.to_string_lossy())).map_err(|e| e.to_string())?;
    launchctl(&["bootstrap", &domain()?, &path.to_string_lossy()]).inspect_err(|_| {
        std::fs::remove_file(&path).ok();
    })
}

pub fn disable() -> Result<(), String> {
    let result = launchctl(&["bootout", &format!("{}/{LABEL}", domain()?)]);
    std::fs::remove_file(plist_path()).ok();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_escapes_paths_and_passes_flag() {
        let p = plist("/A&B/<x>/mailbox", "/l.log");
        assert!(p.contains("<string>/A&amp;B/&lt;x&gt;/mailbox</string><string>--send-due</string>"));
        assert!(p.contains("<key>StartInterval</key><integer>60</integer>"));
    }
}
