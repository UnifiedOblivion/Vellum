//! Honest footprint numbers for the About panel: Vellum plus every child process
//! (the WebView2 browser and renderer processes it owns).

use serde::Serialize;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub processes: usize,
    pub working_set_mb: f64,
    pub private_mb: f64,
    pub data_dir: String,
}

fn process_tree(root: u32) -> Vec<u32> {
    let mut pairs = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![root] };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                pairs.push((e.th32ProcessID, e.th32ParentProcessID));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let p = out[i];
        for (pid, ppid) in &pairs {
            if *ppid == p && !out.contains(pid) {
                out.push(*pid);
            }
        }
        i += 1;
    }
    out
}

pub fn app_info() -> AppInfo {
    let pids = process_tree(unsafe { GetCurrentProcessId() });
    let (mut ws, mut private) = (0u64, 0u64);
    for pid in &pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, *pid) {
                let mut c = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                if GetProcessMemoryInfo(h, &mut c, c.cb).is_ok() {
                    ws += c.WorkingSetSize as u64;
                    private += c.PagefileUsage as u64;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        processes: pids.len(),
        working_set_mb: ws as f64 / 1_048_576.0,
        private_mb: private as f64 / 1_048_576.0,
        data_dir: crate::settings::data_dir().to_string_lossy().into(),
    }
}
