use super::{Diag, TITLE};
use crate::core::Core;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, ResetEvent, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HAS_TRAY: bool = true;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "RGBKontrol";
const SERVICE: &str = "OpenRGB";

/// Aynı donanıma yazan programlar. Açıkken renkler titrer veya geri döner.
const CONFLICTING: [(&str, &str); 14] = [
    ("armourycrate.service.exe", "ASUS Armoury Crate"),
    ("armourycrate.exe", "ASUS Armoury Crate"),
    ("lightingservice.exe", "ASUS Aura"),
    ("icue.exe", "Corsair iCUE"),
    ("ledkeeper2.exe", "MSI Mystic Light"),
    ("mysticlight.exe", "MSI Mystic Light"),
    ("rgbfusion.exe", "Gigabyte RGB Fusion"),
    ("gcc.exe", "Gigabyte Control Center"),
    ("asrrgbled.exe", "ASRock Polychrome"),
    ("signalrgb.exe", "SignalRGB"),
    ("nzxt cam.exe", "NZXT CAM"),
    ("l-connect 3.exe", "Lian Li L-Connect"),
    ("tt rgb plus.exe", "Thermaltake TT RGB Plus"),
    ("furyctrl.exe", "Kingston FURY CTRL"),
];

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn narrow(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

// ---- Tanılama ----

pub fn diagnose() -> Diag {
    let (service, service_running) = service_state();
    let pawnio = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
        r"SYSTEM\CurrentControlSet\Services\PawnIO",
    ]
    .iter()
    .any(|k| key_exists(k));
    Diag { openrgb: find_openrgb(), service, service_running, pawnio, conflicts: conflicts() }
}

fn key_exists(path: &str) -> bool {
    let mut k: HKEY = null_mut();
    unsafe {
        let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(path).as_ptr(), 0, KEY_QUERY_VALUE, &mut k) == 0;
        if ok {
            RegCloseKey(k);
        }
        ok
    }
}

fn find_openrgb() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned)) {
        // Taşınabilir sürüm "OpenRGB Windows 64-bit" adlı klasöre açılır.
        let subs = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path());
        let subs: Vec<_> = subs
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("OpenRGB")) && p.is_dir())
            .collect();
        dirs.push(dir);
        dirs.extend(subs);
    }
    for v in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        dirs.extend(std::env::var_os(v).map(|p| PathBuf::from(p).join("OpenRGB")));
    }
    dirs.into_iter().map(|d| d.join("OpenRGB.exe")).find(|p| p.is_file())
}

/// (kurulu, çalışıyor)
fn service_state() -> (bool, bool) {
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return (false, false);
        }
        let s = OpenServiceW(m, wide(SERVICE).as_ptr(), SERVICE_QUERY_STATUS);
        let out = if s.is_null() {
            (GetLastError() == ERROR_ACCESS_DENIED, false)
        } else {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            let running = QueryServiceStatus(s, &mut st) != 0 && st.dwCurrentState == SERVICE_RUNNING;
            CloseServiceHandle(s);
            (true, running)
        };
        CloseServiceHandle(m);
        out
    }
}

fn conflicts() -> Vec<&'static str> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap as isize == -1 {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            let name = narrow(&e.szExeFile).to_lowercase();
            out.extend(CONFLICTING.iter().filter(|(exe, _)| *exe == name).map(|(_, label)| *label));
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out.sort_unstable();
    out.dedup();
    out
}

// ---- Program başlatma ----

/// OpenRGB sunucusunu yönetici olarak başlatır; Windows izin penceresi gösterir.
/// RAM'e erişim için yönetici izni gerekir.
pub fn start_openrgb(d: &Diag) -> Result<(), String> {
    if d.service && !d.service_running {
        let mut buf = [0u16; 260];
        unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        let sc = PathBuf::from(narrow(&buf)).join("sc.exe");
        return shell("runas", sc.as_os_str(), "start OpenRGB", SW_HIDE);
    }
    let exe = d.openrgb.as_ref().ok_or("OpenRGB bulunamadı. Önce OpenRGB'yi kurun.")?;
    shell("runas", exe.as_os_str(), "--server --startminimized", SW_SHOWNORMAL)
}

pub fn open_url(url: &str) -> Result<(), String> {
    shell("open", OsStr::new(url), "", SW_SHOWNORMAL)
}

fn shell(verb: &str, file: &OsStr, args: &str, show: i32) -> Result<(), String> {
    let dir = Path::new(file).parent().filter(|p| p.is_absolute()).map(wide);
    let dir = dir.as_ref().map_or(null(), |d| d.as_ptr());
    let r =
        unsafe { ShellExecuteW(null_mut(), wide(verb).as_ptr(), wide(file).as_ptr(), wide(args).as_ptr(), dir, show) }
            as isize;
    match r {
        33.. => Ok(()),
        5 => Err("Yönetici izni verilmedi.".into()),
        _ => Err(format!("Açılamadı (kod {r}): {}", file.to_string_lossy())),
    }
}

// ---- Pencere ----

pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// Uygulamanın tek kopya çalışmasını sağlar. Tutamaç süreç bitene kadar açık kalır.
pub fn first_instance() -> bool {
    unsafe {
        let h = CreateMutexW(null(), 0, wide("Local\\RGBKontrol").as_ptr());
        let first = !(h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS);
        if first {
            open_event(); // bekleyen olmadan gelen istek kaybolmasın diye açık kalır
        }
        first
    }
}

fn window() -> Option<HWND> {
    // winit pencerelerinin sınıf adı; aynı adlı bir klasör penceresiyle karışmasın.
    let h = unsafe { FindWindowW(wide("Window Class").as_ptr(), wide(TITLE).as_ptr()) };
    (!h.is_null()).then_some(h)
}

/// Pencere henüz yoksa "aç" isteği, süreçler arası bu olayla iletilir.
fn open_event() -> HANDLE {
    unsafe { CreateEventW(null(), 0, 0, wide("Local\\RGBKontrolAc").as_ptr()) }
}

/// Arka planda başlatılınca pencere ilk istenene kadar oluşturulmaz.
pub fn wait_for_open() {
    unsafe { WaitForSingleObject(open_event(), INFINITE) };
}

/// Pencere açılırken gelen fazladan istekler, kapatınca yeniden açtırmasın.
pub fn discard_open() {
    unsafe {
        let e = open_event();
        ResetEvent(e);
        CloseHandle(e);
    }
}

pub fn show_window() {
    match window() {
        Some(h) => unsafe {
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        },
        None => unsafe {
            let e = open_event();
            SetEvent(e);
            CloseHandle(e);
        },
    }
}

pub fn show_error(m: &str) {
    unsafe { MessageBoxW(null_mut(), wide(m).as_ptr(), wide(TITLE).as_ptr(), MB_ICONERROR) };
}

// ---- Otomatik başlatma ----

pub fn autostart() -> bool {
    let mut n = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(RUN_NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut n,
        ) == 0
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    let code = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let v = wide(format!("\"{}\" --arkaplan", exe.display()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                v.as_ptr().cast(),
                (v.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if code == 0 || (!on && !autostart()) {
        Ok(())
    } else {
        Err(format!("Kayıt defterine yazılamadı (kod {code})."))
    }
}

// ---- Tepsi ----

pub fn start_tray(core: Arc<Core>) {
    std::thread::spawn(move || {
        if let Err(e) = tray(core) {
            crate::log(format!("tepsi simgesi oluşturulamadı: {e}"));
        }
    });
}

fn tray(core: Arc<Core>) -> Result<(), Box<dyn std::error::Error>> {
    let open = MenuItem::new("Aç", true, None);
    let power = CheckMenuItem::new("Işıklar açık", true, core.config().power, None);
    let quit = MenuItem::new("Çıkış", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &power, &PredefinedMenuItem::separator(), &quit])?;
    let (rgba, w, h) = crate::icon();
    let _tray = TrayIconBuilder::new()
        .with_tooltip(TITLE)
        .with_icon(Icon::from_rgba(rgba, w, h)?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    unsafe {
        // Menü tikinin arayüzdeki düğmeyle eşit kalması için saniyede bir uyan.
        SetTimer(null_mut(), 0, 1000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_window();
                }
            }
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                if e.id == open.id() {
                    show_window();
                } else if e.id == power.id() {
                    core.toggle_power();
                } else if e.id == quit.id() {
                    core.shutdown();
                    std::process::exit(0);
                }
            }
            let on = core.config().power;
            if power.is_checked() != on {
                power.set_checked(on);
            }
        }
    }
    Ok(())
}
