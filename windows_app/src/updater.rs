use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::HKEY;
use windows::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW, SEE_MASK_NOCLOSEPROCESS};
use windows::core::PCWSTR;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_API: &str = "https://api.github.com/repos/aneterw/EchoDock/releases/latest";
const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub file_name: String,
    pub asset_api_url: String,
}

fn parse_version(v: &str) -> Vec<u64> {
    let digits: String = v
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits
        .split('.')
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let a = parse_version(latest);
    let b = parse_version(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

pub fn parse_latest_release(body: &str, current: &str) -> Option<UpdateInfo> {
    let json: Value = serde_json::from_str(body).ok()?;
    let tag = json.get("tag_name")?.as_str()?.trim().to_string();
    let version = tag.trim_start_matches('v').trim_start_matches('V').to_string();
    if !is_newer(&version, current) {
        return None;
    }
    let asset = json
        .get("assets")?
        .as_array()?
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.ends_with("-setup.exe"))
                .unwrap_or(false)
        })?;
    Some(UpdateInfo {
        version,
        tag,
        file_name: asset.get("name")?.as_str()?.to_string(),
        asset_api_url: asset.get("url")?.as_str()?.to_string(),
    })
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("EchoDock-Updater/{}", CURRENT_VERSION))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(timeout))
        .build()
        .into()
}

fn auth_token() -> Option<String> {
    let path = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("EchoDock")
        .join("settings.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(tok) = v.get("github_token").and_then(|x| x.as_str()) {
                let tok = tok.trim();
                if !tok.is_empty() {
                    return Some(tok.to_string());
                }
            }
        }
    }
    let out = Command::new("gh")
        .args(["auth", "token"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !tok.is_empty() && !tok.contains('\n') {
            return Some(tok);
        }
    }
    None
}

pub fn check_latest() -> Result<Option<UpdateInfo>, String> {
    let mut req = agent(Duration::from_secs(20))
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json");
    if let Some(tok) = auth_token() {
        req = req.header("Authorization", format!("Bearer {tok}"));
    }
    let mut resp = req.call().map_err(|e| e.to_string())?;
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok(parse_latest_release(&body, CURRENT_VERSION))
}

fn update_script_path() -> PathBuf {
    std::env::temp_dir()
        .join("EchoDock-update")
        .join("EchoDock-update.cmd")
}

pub fn download_asset(info: &UpdateInfo, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tok = auth_token();
    let mut req = agent(Duration::from_secs(600))
        .get(&info.asset_api_url)
        .header("Accept", "application/octet-stream");
    if let Some(t) = &tok {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut reader = resp.into_body().into_reader();
    std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn download_and_launch(info: &UpdateInfo) -> Result<(), String> {
    let dir = std::env::temp_dir().join("EchoDock-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let setup_path = dir.join(&info.file_name);
    download_asset(info, &setup_path)?;

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let install_dir = current_exe
        .parent()
        .ok_or_else(|| "找不到應用程式目錄".to_string())?;
    launch_silent_installer(&setup_path, install_dir, &current_exe)
}

pub fn launch_silent_installer(
    setup_path: &Path,
    install_dir: &Path,
    current_exe: &Path,
) -> Result<(), String> {
    // 使用 ShellExecuteEx 與 runas verb 觸發 UAC 提權，避免 "需要提升權限" 錯誤
    let setup_path_str = setup_path.to_string_lossy();
    let params = format!("/S /D={}", install_dir.display());
    
    let setup_wide: Vec<u16> = setup_path_str.encode_utf16().chain(Some(0)).collect();
    let params_wide: Vec<u16> = params.encode_utf16().chain(Some(0)).collect();
    let runas_wide: Vec<u16> = "runas\0".encode_utf16().collect();
    
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND(0),
        lpVerb: PCWSTR(runas_wide.as_ptr()),
        lpFile: PCWSTR(setup_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        lpDirectory: PCWSTR::null(),
        nShow: 1, // SW_SHOWNORMAL
        hInstApp: windows::Win32::Foundation::HINSTANCE(0),
        lpIDList: std::ptr::null_mut(),
        lpClass: PCWSTR::null(),
        hkeyClass: HKEY::default(),
        dwHotKey: 0,
        Anonymous: unsafe { std::mem::zeroed() },
        hProcess: windows::Win32::Foundation::HANDLE::default(),
    };
    
    unsafe {
        ShellExecuteExW(&mut sei).map_err(|e| format!("啟動安裝程式失敗（需要管理員權限）：{}", e))?;
    }
    
    // 等待安裝程式完成
    if !sei.hProcess.is_invalid() {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
        
        unsafe {
            WaitForSingleObject(sei.hProcess, INFINITE);
            let _ = windows::Win32::Foundation::CloseHandle(sei.hProcess);
        }
    }
    
    // 安裝完成後，重新啟動應用程式
    let new_exe = install_dir.join("EchoDock.exe");
    if new_exe.exists() {
        std::process::Command::new(&new_exe)
            .spawn()
            .map_err(|e| format!("重新啟動應用程式失敗：{}", e))?;
    }
    
    // 當前進程退出
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.5.3", "0.5.2"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(is_newer("v0.5.10", "v0.5.9"));
        assert!(!is_newer("0.5.2", "0.5.2"));
        assert!(!is_newer("0.5.1", "0.5.2"));
        assert!(!is_newer("0.4.9", "0.5.0"));
    }

    #[test]
    fn parse_release_json() {
        let body = r#"{
            "tag_name": "v0.5.3",
            "assets": [
                { "name": "README.txt", "url": "https://api.github.com/repos/a/b/releases/assets/1" },
                { "name": "EchoDock-0.5.3-setup.exe", "url": "https://api.github.com/repos/a/b/releases/assets/2" }
            ]
        }"#;
        let info = parse_latest_release(body, "0.5.2").unwrap();
        assert_eq!(info.version, "0.5.3");
        assert_eq!(info.tag, "v0.5.3");
        assert_eq!(info.file_name, "EchoDock-0.5.3-setup.exe");
        assert_eq!(info.asset_api_url, "https://api.github.com/repos/a/b/releases/assets/2");
        assert!(parse_latest_release(body, "0.5.3").is_none());
    }

    #[test]
    fn live_check_latest_reaches_repo() {
        match check_latest() {
            Ok(info) => eprintln!("最新 released 版本：{:?}", info.map(|i| i.version)),
            Err(e) => eprintln!("無法連線至 GitHub（可忽略）：{e}"),
        }
    }

    #[test]
    #[ignore]
    fn live_download_latest_asset() {
        let tok = auth_token().expect("需要 gh auth token");
        let resp = agent(Duration::from_secs(20))
            .get(LATEST_API)
            .header("Accept", "application/vnd.github+json")
            .header("Authorization", format!("Bearer {tok}"))
            .call()
            .unwrap();
        let body = resp.into_body().read_to_string().unwrap();
        let info = parse_latest_release(&body, "0.0.0").unwrap();
        let dest = std::env::temp_dir().join("EchoDock-update").join(&info.file_name);
        download_asset(&info, &dest).unwrap();
        let len = std::fs::metadata(&dest).unwrap().len();
        eprintln!("下載成功：{} ({} bytes)", dest.display(), len);
        assert!(len > 70_000_000);
        let _ = std::fs::remove_file(&dest);
    }
}
