#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, MAX_PATH, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    InvalidateRect, Polygon, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, HBRUSH, HDC, HFONT,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, ShellExecuteW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    BROWSEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, DrawIconEx, GetClientRect,
    GetDlgCtrlID, GetMessageW, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, KillTimer,
    LoadCursorW, LoadIconW, LoadImageW, MessageBoxW, PostQuitMessage, RegisterClassW, SendMessageW,
    SetCursor, SetTimer, SetWindowTextW, ShowWindow, TranslateMessage, BS_OWNERDRAW, CS_HREDRAW,
    CS_VREDRAW, DI_NORMAL, ES_AUTOHSCROLL, ES_MULTILINE, ES_READONLY, HICON, IDC_ARROW, IDC_HAND,
    IMAGE_ICON, LR_DEFAULTCOLOR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOWNORMAL, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
    WS_VSCROLL,
};

mod pak_update;

// --- Design Tokens (Silver Palace Victorian-Noir × Obsidian Gold) ---
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const C_CANVAS: COLORREF = rgb(9, 13, 22);        // #090D16
const C_CARD: COLORREF = rgb(17, 23, 38);         // #111726
const C_CARD_DEV: COLORREF = rgb(14, 20, 33);     // #0E1421
const C_CARD_ALT: COLORREF = rgb(22, 31, 51);     // #161F33
const C_INPUT_BG: COLORREF = rgb(12, 17, 29);     // #0C111D
const C_BORDER: COLORREF = rgb(34, 45, 69);       // #222D45
const C_BORDER_HI: COLORREF = rgb(52, 68, 102);   // #344466
const C_GOLD: COLORREF = rgb(212, 175, 106);      // #D4AF6A
const C_GOLD_HOVER: COLORREF = rgb(229, 197, 133);// #E5C585
const C_GOLD_PRESS: COLORREF = rgb(184, 147, 79); // #B8934F
const C_GOLD_DIM: COLORREF = rgb(98, 80, 48);     // #625030
const C_BLUE_ACCENT: COLORREF = rgb(72, 130, 214);// #4882D6
const C_TEXT: COLORREF = rgb(241, 244, 250);      // #F1F4FA
const C_TEXT_SUB: COLORREF = rgb(142, 158, 186);  // #8E9EBA
const C_TEXT_MUTED: COLORREF = rgb(104, 120, 148);// #687894
const C_TEXT_DARK: COLORREF = rgb(11, 15, 24);    // #0B0F18

const APP_VERSION: &str = "v1.1";
const PAK_NAME: &str = "pakchunk99999-ViMod-WindowsClient_99_P.pak";
const LOADER_DLL: &str = "xinput1_4.dll";
const DEFAULT_GAME_DIR: &str = r"C:\Program Files\SilverPalaceLauncherGlobal\Silver Palace";

const ID_EDIT_PATH: isize = 101;
const ID_BTN_INSTALL: isize = 201;
const ID_BTN_RESTORE: isize = 202;
const ID_BTN_REBUILD: isize = 203;
const ID_BTN_OCR: isize = 204;
const ID_BTN_REFRESH: isize = 205;
const ID_BTN_UID: isize = 206;
const ID_BTN_UPDATE: isize = 207;
const ID_BTN_BROWSE: isize = 208;
const ID_EDIT_LOG: isize = 301;
const TIMER_AUTOCLOSE: usize = 99;
const TIMER_PAK_UPDATE: usize = 100;
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLLCARET: u32 = 0x00B7;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ModState {
    StockEnglish,
    VietnameseInstalled,
    PartialOrModified,
    GameDirMissing,
}

#[derive(Clone, Debug)]
struct StatusSnapshot {
    game_running: bool,
    state: ModState,
    installed_pak_bytes: Option<u64>,
    built_pak_bytes: Option<u64>,
    has_backup: bool,
}

struct AppHandles {
    edit_path: HWND,
    edit_log: HWND,
    btn_hwnds: [(isize, HWND); 8],
    hovered_btn: Option<isize>,
    icon_hdr: HICON,
    brush_input: HBRUSH,
    font_ui: HFONT,
    font_btn: HFONT,
    font_btn_sm: HFONT,
    font_mono: HFONT,
    status: Option<StatusSnapshot>,
    log_text: String,
    pending_update: Option<PendingPakUpdate>,
}

struct PendingPakUpdate {
    game_dir: PathBuf,
    result: Receiver<Result<String, OpError>>,
}

// SAFETY: Win32 handles are only accessed on the main UI thread.
unsafe impl Send for AppHandles {}

static APP: Mutex<Option<AppHandles>> = Mutex::new(None);

fn appdata_local() -> PathBuf {
    env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Users\Public"))
}

fn mod_build_win64_dir() -> PathBuf {
    appdata_local().join(r"SilverPalaceViTools\mod_build\SilverPalace\Binaries\Win64")
}

// Che UID: mặc định BẬT. Lưu lựa chọn trong file cờ; áp dụng khi Build lại .pak.
fn uid_flag_path() -> PathBuf {
    appdata_local().join(r"SilverPalaceViTools\hide_uid.flag")
}

fn uid_hidden() -> bool {
    fs::read_to_string(uid_flag_path()).map(|s| s.trim() != "0").unwrap_or(true)
}

fn set_uid_hidden(on: bool) -> std::io::Result<()> {
    let p = uid_flag_path();
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(p, if on { "1" } else { "0" })
}

fn backup_dir() -> PathBuf {
    appdata_local().join(r"SilverPalaceViTools\backup")
}

fn game_win64_dir(game_dir: &Path) -> PathBuf {
    game_dir.join(r"SilverPalace\Binaries\Win64")
}

fn find_project_file(rel: &str) -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            for cand in [dir.join(rel), dir.join(r"..\..").join(rel)] {
                if cand.exists() {
                    return Some(cand);
                }
            }
        }
    }
    let cwd = PathBuf::from(rel);
    if cwd.exists() { Some(cwd) } else { None }
}

fn browse_for_game_folder(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let title = HSTRING::from("Chọn thư mục cài game Silver Palace (chứa thư mục con SilverPalace)");
        let mut display = [0u16; MAX_PATH as usize];
        let bi = BROWSEINFOW {
            hwndOwner: hwnd,
            pszDisplayName: windows::core::PWSTR(display.as_mut_ptr()),
            lpszTitle: PCWSTR(title.as_ptr()),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            ..Default::default()
        };
        let pidl = SHBrowseForFolderW(&bi);
        let picked = if !pidl.is_null() {
            let mut path_buf = [0u16; MAX_PATH as usize];
            let ok = SHGetPathFromIDListW(pidl, &mut path_buf).as_bool();
            CoTaskMemFree(Some(pidl.cast()));
            if ok {
                let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
                Some(PathBuf::from(String::from_utf16_lossy(&path_buf[..len])))
            } else {
                None
            }
        } else {
            None
        };
        if com_ok {
            CoUninitialize();
        }
        picked
    }
}

fn is_game_client_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut running = false;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                if name.starts_with("silverpalaceclient") {
                    running = true;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        running
    }
}

fn inspect_status(game_dir: &Path, mod_win64: &Path, bk_dir: &Path, game_running: bool) -> StatusSnapshot {
    let win64 = game_win64_dir(game_dir);
    let pak = win64.join(PAK_NAME);
    let dll = win64.join(LOADER_DLL);
    let built = mod_win64.join(PAK_NAME);

    let state = if !win64.exists() {
        ModState::GameDirMissing
    } else if pak.exists() && dll.exists() {
        ModState::VietnameseInstalled
    } else if !pak.exists() && !dll.exists() {
        ModState::StockEnglish
    } else {
        ModState::PartialOrModified
    };

    let installed_pak_bytes = fs::metadata(&pak).ok().map(|m| m.len());
    let built_pak_bytes = fs::metadata(&built).ok().map(|m| m.len());
    let has_backup = bk_dir
        .join("pakchunk99999-ViMod-WindowsClient_99_P.backup_before_chuyenan_ui.pak")
        .exists()
        || bk_dir.join(PAK_NAME).exists();

    StatusSnapshot {
        game_running,
        state,
        installed_pak_bytes,
        built_pak_bytes,
        has_backup,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum OpError {
    GameRunning,
    PermissionDenied,
    Message(String),
}

fn install_translation(game_dir: &Path, mod_win64: &Path, bk_dir: &Path, game_running: bool) -> Result<String, OpError> {
    if game_running {
        return Err(OpError::GameRunning);
    }
    let dst_dir = game_win64_dir(game_dir);
    if !dst_dir.exists() {
        return Err(OpError::Message(format!("Không tìm thấy thư mục game: {}", dst_dir.display())));
    }
    let src_pak = mod_win64.join(PAK_NAME);
    let src_dll = mod_win64.join(LOADER_DLL);
    if !src_pak.exists() {
        return Err(OpError::Message("Chưa có file .pak cục bộ. Hãy tải từ GitHub hoặc bấm 'Đồng Bộ & Build .pak' trước.".into()));
    }

    let _ = fs::create_dir_all(bk_dir);
    let dst_pak = dst_dir.join(PAK_NAME);
    let dst_dll = dst_dir.join(LOADER_DLL);

    if dst_pak.exists() && !bk_dir.join(PAK_NAME).exists() {
        let _ = fs::copy(&dst_pak, bk_dir.join(PAK_NAME));
    }
    if dst_dll.exists() && !bk_dir.join(LOADER_DLL).exists() {
        let _ = fs::copy(&dst_dll, bk_dir.join(LOADER_DLL));
    }

    copy_checked(&src_pak, &dst_pak)?;
    if src_dll.exists() {
        copy_checked(&src_dll, &dst_dll)?;
    }
    let mb = fs::metadata(&dst_pak).map(|m| m.len() as f64 / 1_048_576.0).unwrap_or(0.0);
    Ok(format!("Đã cài bản dịch Việt hóa ({mb:.2} MB) vào thư mục game."))
}

fn restore_stock_english(game_dir: &Path, bk_dir: &Path, game_running: bool) -> Result<String, OpError> {
    if game_running {
        return Err(OpError::GameRunning);
    }
    let dst_dir = game_win64_dir(game_dir);
    if !dst_dir.exists() {
        return Err(OpError::Message(format!("Không tìm thấy thư mục game: {}", dst_dir.display())));
    }
    let _ = fs::create_dir_all(bk_dir);
    let mut removed = Vec::new();
    for fname in [PAK_NAME, LOADER_DLL] {
        let target = dst_dir.join(fname);
        if target.exists() {
            let _ = fs::copy(&target, bk_dir.join(fname));
            if let Err(e) = fs::remove_file(&target) {
                if e.kind() == ErrorKind::PermissionDenied {
                    return Err(OpError::PermissionDenied);
                }
                return Err(OpError::Message(format!("Không xóa được {}: {e}", target.display())));
            }
            removed.push(fname);
        }
    }
    if removed.is_empty() {
        Ok("Thư mục game vốn đã ở bản gốc tiếng Anh (sạch).".into())
    } else {
        Ok(format!("Đã sao lưu và gỡ {} → Game đã về bản gốc tiếng Anh.", removed.join(", ")))
    }
}

fn copy_checked(src: &Path, dst: &Path) -> Result<(), OpError> {
    fs::copy(src, dst).map(|_| ()).map_err(|e| {
        if e.kind() == ErrorKind::PermissionDenied {
            OpError::PermissionDenied
        } else {
            OpError::Message(format!("Lỗi chép {}: {e}", dst.display()))
        }
    })
}

fn request_elevated_action(hwnd: HWND, flag: &str, game_dir: &Path) -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let exe_h = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(format!("{flag} \"{}\"", game_dir.display()));
    let ret = unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("runas"),
            PCWSTR(exe_h.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret.0 as isize) <= 32 {
        Err("Đã hủy cấp quyền Administrator (UAC).".into())
    } else {
        Ok(())
    }
}

fn invalidate_button(id: isize) {
    let target = APP
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|a| a.btn_hwnds.iter().find(|(i, _)| *i == id).map(|(_, h)| *h));
    if let Some(h) = target {
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn start_pak_update(hwnd: HWND, game_dir: PathBuf) -> Result<(), String> {
    let (sender, result) = mpsc::channel();
    let target = game_dir.clone();
    if unsafe { SetTimer(Some(hwnd), TIMER_PAK_UPDATE, 150, None) } == 0 {
        return Err("Không thể theo dõi quá trình tải file .pak.".into());
    }
    if let Err(err) = std::thread::Builder::new().name("pak-update".into()).spawn(move || {
        let _ = sender.send(pak_update::update_latest(&target));
    }) {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_PAK_UPDATE); }
        return Err(format!("Không thể bắt đầu cập nhật file .pak: {err}"));
    }
    APP.lock().unwrap().as_mut().unwrap().pending_update = Some(PendingPakUpdate { game_dir, result });
    invalidate_button(ID_BTN_UPDATE);
    Ok(())
}

fn finish_pak_update(hwnd: HWND) {
    let (game_dir, result) = {
        let mut guard = APP.lock().unwrap();
        let Some(pending) = guard.as_mut().and_then(|app| app.pending_update.as_mut()) else { return };
        let result = match pending.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(OpError::Message("Tác vụ cập nhật file .pak đã dừng.".into())),
        };
        let game_dir = pending.game_dir.clone();
        guard.as_mut().unwrap().pending_update = None;
        (game_dir, result)
    };
    invalidate_button(ID_BTN_UPDATE);
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_PAK_UPDATE);
        match result {
            Ok(message) => {
                append_log(hwnd, &format!("[OK] {message}"));
                refresh_status(hwnd);
            }
            Err(OpError::GameRunning) => append_log(hwnd, "[Cập nhật] Hãy tắt game trước khi cập nhật file .pak."),
            Err(OpError::PermissionDenied) => {
                match request_elevated_action(hwnd, "--apply-pak-update", &game_dir) {
                    Ok(()) => append_log(hwnd, "[UAC] Đã gửi yêu cầu cập nhật file .pak qua Administrator."),
                    Err(err) => append_log(hwnd, &format!("[Lỗi] {err}")),
                }
            }
            Err(OpError::Message(err)) => append_log(hwnd, &format!("[Lỗi] {err}")),
        }
    }
}

fn rebuild_pak_from_ui() -> Result<String, String> {
    if let Some(script) = find_project_file("localize_ui.py") {
        let root = script.parent().unwrap_or(Path::new("."));
        let pipeline = [
            script.clone(),
            root.join(r"chapter1_l10n\extract_and_localize_ch1.py"),
            root.join(r"combat_gear_l10n\localize_combat_and_gear.py"),
            root.join(r"hilbert_hotel_l10n\localize_hilbert_hotel.py"),
            root.join(r"motive_l10n\localize_motives.py"),
            root.join(r"char_tags_l10n\localize_char_tags.py"),
            root.join(r"minigames_l10n\localize_minigames_and_hilbert.py"),
        ];
        for step in &pipeline {
            if step.exists() {
                let out = Command::new("python").arg(step).output().map_err(|e| format!("Lỗi chạy python: {e}"))?;
                if !out.status.success() {
                    return Err(format!("{} lỗi: {}", step.display(), String::from_utf8_lossy(&out.stderr)));
                }
            }
        }
        let latest_json = [
            root.join(r"minigames_l10n\textmap_vi_minigames.json"),
            root.join(r"char_tags_l10n\textmap_vi_char_tags.json"),
            root.join(r"motive_l10n\textmap_vi_motives.json"),
            root.join(r"hilbert_hotel_l10n\textmap_vi_hilbert.json"),
            root.join(r"combat_gear_l10n\textmap_vi_combat_gear.json"),
            root.join(r"chapter1_l10n\textmap_vi_ch1.json"),
            root.join(r"ui_translated\textmap_vi_ui.json"),
        ]
        .into_iter()
        .find(|p| p.exists());
        let target_json = appdata_local().join(r"SilverPalaceViTools\data\textmap_vi_full.json");
        if let Some(src_json) = latest_json {
            if target_json.parent().is_some_and(|p| p.exists()) {
                fs::copy(&src_json, &target_json).map_err(|e| format!("Lỗi đồng bộ JSON: {e}"))?;
            }
        }
    }
    let tool = appdata_local().join(r"Programs\SilverPalaceTools Viet Hoa\silverpalace-vi-tools.exe");
    let tool = if tool.exists() {
        tool
    } else {
        find_project_file(r"imported\silverpalace-vi-tools.exe")
            .ok_or_else(|| "Không tìm thấy silverpalace-vi-tools.exe để build .pak".to_string())?
    };
    let wd = tool.parent().unwrap_or(Path::new("."));
    let mut build_args = vec!["--build-mod"];
    if uid_hidden() {
        build_args.extend(["--hide-uid", "--hide-uid-footer"]);
    }
    let status = Command::new(&tool)
        .args(&build_args)
        .current_dir(wd)
        .status()
        .map_err(|e| format!("Lỗi gọi tool đóng gói: {e}"))?;
    if !status.success() {
        return Err(format!("Đóng gói .pak thất bại (exit={:?})", status.code()));
    }
    Ok("Đã đồng bộ trọn bộ bản dịch và đóng gói lại .pak thành công.".into())
}

fn get_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn set_win_text(hwnd: HWND, text: &str) {
    let h = HSTRING::from(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(h.as_ptr()));
    }
}

fn append_log(hwnd: HWND, line: &str) {
    let (edit_log, full) = {
        let mut guard = APP.lock().unwrap();
        let Some(app) = guard.as_mut() else { return };
        if !app.log_text.is_empty() {
            app.log_text.push_str("\r\n");
        }
        app.log_text.push_str(line);
        (app.edit_log, app.log_text.clone())
    };
    set_win_text(edit_log, &full);
    unsafe {
        let end = GetWindowTextLengthW(edit_log) as usize;
        SendMessageW(edit_log, EM_SETSEL, Some(WPARAM(end)), Some(LPARAM(end as isize)));
        SendMessageW(edit_log, EM_SCROLLCARET, None, None);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn refresh_status(hwnd: HWND) -> StatusSnapshot {
    let path_str = {
        let guard = APP.lock().unwrap();
        guard.as_ref().map(|a| get_edit_text(a.edit_path)).unwrap_or_else(|| DEFAULT_GAME_DIR.into())
    };
    let snap = inspect_status(
        Path::new(path_str.trim()),
        &mod_build_win64_dir(),
        &backup_dir(),
        is_game_client_running(),
    );
    {
        let mut guard = APP.lock().unwrap();
        if let Some(app) = guard.as_mut() {
            app.status = Some(snap.clone());
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    snap
}

// --- Canvas & Victorian-Noir Drawing Primitives ---

unsafe fn draw_rounded_box(hdc: HDC, l: i32, t: i32, r: i32, b: i32, rad: i32, fill: COLORREF, border: COLORREF, pen_w: i32) {
    let br = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, pen_w, border);
    let ob = SelectObject(hdc, br.into());
    let op = SelectObject(hdc, pen.into());
    let _ = RoundRect(hdc, l, t, r, b, rad, rad);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br.into());
    let _ = DeleteObject(pen.into());
}

unsafe fn draw_text_line(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32, color: COLORREF, flags: u32) {
    SetTextColor(hdc, color);
    let mut rc = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, &mut wide, &mut rc, windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(flags));
}

unsafe fn draw_fallback_crest(hdc: HDC, x: i32, y: i32, size: i32) {
    draw_rounded_box(hdc, x, y, x + size, y + size, 10, rgb(18, 25, 42), C_GOLD_DIM, 1);
    let cx = x + size / 2;
    let cy = y + size / 2;
    let r = size / 2 - 7;
    let pts = [
        POINT { x: cx, y: cy - r },
        POINT { x: cx + r, y: cy },
        POINT { x: cx, y: cy + r },
        POINT { x: cx - r, y: cy },
    ];
    let br = CreateSolidBrush(C_GOLD);
    let pen = CreatePen(PS_SOLID, 1, C_GOLD_HOVER);
    let ob = SelectObject(hdc, br.into());
    let op = SelectObject(hdc, pen.into());
    let _ = Polygon(hdc, &pts);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br.into());
    let _ = DeleteObject(pen.into());

    let inner = r / 2 - 1;
    let ipts = [
        POINT { x: cx, y: cy - inner },
        POINT { x: cx + inner, y: cy },
        POINT { x: cx, y: cy + inner },
        POINT { x: cx - inner, y: cy },
    ];
    let ibr = CreateSolidBrush(C_CARD);
    let ipen = CreatePen(PS_SOLID, 1, C_CARD);
    let ob2 = SelectObject(hdc, ibr.into());
    let op2 = SelectObject(hdc, ipen.into());
    let _ = Polygon(hdc, &ipts);
    SelectObject(hdc, ob2);
    SelectObject(hdc, op2);
    let _ = DeleteObject(ibr.into());
    let _ = DeleteObject(ipen.into());
}

unsafe fn draw_badge(hdc: HDC, font: HFONT, x: i32, y: i32, w: i32, h: i32, text: &str, bg: COLORREF, border: COLORREF, dot: COLORREF, fg: COLORREF) {
    draw_rounded_box(hdc, x, y, x + w, y + h, h, bg, border, 1);
    let dot_br = CreateSolidBrush(dot);
    let dot_pen = CreatePen(PS_SOLID, 1, dot);
    let ob = SelectObject(hdc, dot_br.into());
    let op = SelectObject(hdc, dot_pen.into());
    let cy = y + h / 2;
    let _ = Ellipse(hdc, x + 12, cy - 4, x + 20, cy + 4);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(dot_br.into());
    let _ = DeleteObject(dot_pen.into());

    let of = SelectObject(hdc, font.into());
    draw_text_line(hdc, text, x + 26, y, x + w - 10, y + h, fg, DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
    SelectObject(hdc, of);
}

unsafe fn draw_metric_card(hdc: HDC, f_lbl: HFONT, f_val: HFONT, x: i32, y: i32, w: i32, h: i32, label: &str, value: &str, val_color: COLORREF) {
    draw_rounded_box(hdc, x, y, x + w, y + h, 10, C_CARD_ALT, C_BORDER, 1);
    let of = SelectObject(hdc, f_lbl.into());
    draw_text_line(hdc, label, x + 14, y + 8, x + w - 10, y + 25, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
    SelectObject(hdc, f_val.into());
    draw_text_line(hdc, value, x + 14, y + 26, x + w - 10, y + h - 4, val_color, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
    SelectObject(hdc, of);
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT) {
    let id = dis.CtlID as isize;
    let pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;
    let (hovered, updating, font_btn, font_btn_sm) = {
        let g = APP.lock().unwrap();
        let h = g.as_ref().is_some_and(|a| a.hovered_btn == Some(id));
        let u = g.as_ref().is_some_and(|a| a.pending_update.is_some());
        let f = g.as_ref().map(|a| a.font_btn).unwrap_or_default();
        let fs = g.as_ref().map(|a| a.font_btn_sm).unwrap_or_default();
        (h, u, f, fs)
    };

    // Match host card background so rounded corners blend cleanly
    let host_bg = match id {
        ID_BTN_UPDATE | ID_BTN_INSTALL | ID_BTN_RESTORE => C_CARD,
        ID_BTN_REBUILD | ID_BTN_UID | ID_BTN_OCR => C_CARD_DEV,
        _ => C_CANVAS,
    };

    let (fill, border, fg, label, use_sm) = match id {
        ID_BTN_UPDATE => {
            if updating {
                (
                    rgb(46, 36, 18),
                    C_GOLD_DIM,
                    C_GOLD_HOVER,
                    "Đang kiểm tra & tải bản .pak mới nhất từ GitHub...",
                    false,
                )
            } else {
                (
                    if pressed { C_GOLD_PRESS } else if hovered { C_GOLD_HOVER } else { C_GOLD },
                    C_GOLD_HOVER,
                    C_TEXT_DARK,
                    "Cập Nhật Bản Việt Hóa Mới Nhất Từ GitHub (.pak)",
                    false,
                )
            }
        }
        ID_BTN_INSTALL => (
            if pressed { rgb(14, 48, 36) } else if hovered { rgb(22, 68, 52) } else { rgb(16, 54, 41) },
            if hovered { rgb(52, 211, 153) } else { rgb(34, 134, 92) },
            rgb(134, 239, 192),
            "Cài Bản Dịch Cục Bộ (.pak)",
            false,
        ),
        ID_BTN_RESTORE => (
            if pressed { rgb(20, 27, 44) } else if hovered { rgb(34, 46, 72) } else { rgb(24, 33, 54) },
            if hovered { rgb(92, 114, 160) } else { C_BORDER_HI },
            C_TEXT,
            "Khôi Phục Bản Gốc Tiếng Anh",
            false,
        ),
        ID_BTN_REBUILD => (
            if pressed { rgb(18, 25, 40) } else if hovered { rgb(30, 41, 64) } else { C_CARD_ALT },
            if hovered { rgb(82, 102, 144) } else { C_BORDER },
            rgb(214, 224, 240),
            "Đồng Bộ & Build .pak",
            true,
        ),
        ID_BTN_UID => {
            if uid_hidden() {
                (
                    if pressed { rgb(14, 44, 34) } else if hovered { rgb(20, 62, 48) } else { rgb(15, 48, 37) },
                    if hovered { rgb(52, 211, 153) } else { rgb(34, 130, 88) },
                    rgb(110, 231, 183),
                    "Che UID: ĐANG BẬT",
                    true,
                )
            } else {
                (
                    if pressed { rgb(20, 27, 44) } else if hovered { rgb(34, 46, 72) } else { C_CARD_ALT },
                    if hovered { rgb(82, 104, 148) } else { C_BORDER },
                    C_TEXT_SUB,
                    "Che UID: ĐANG TẮT",
                    true,
                )
            }
        }
        ID_BTN_OCR => (
            if pressed { rgb(15, 30, 52) } else if hovered { rgb(24, 48, 82) } else { rgb(17, 35, 60) },
            if hovered { rgb(86, 148, 236) } else { rgb(46, 98, 168) },
            rgb(164, 206, 255),
            "Mở OCR Overlay",
            true,
        ),
        ID_BTN_BROWSE => (
            if pressed { rgb(22, 31, 50) } else if hovered { rgb(34, 46, 72) } else { C_CARD_ALT },
            if hovered { C_GOLD_DIM } else { C_BORDER_HI },
            C_TEXT,
            "Chọn...",
            true,
        ),
        ID_BTN_REFRESH => (
            if pressed { rgb(20, 28, 44) } else if hovered { rgb(32, 42, 66) } else { C_CARD_ALT },
            if hovered { C_GOLD_DIM } else { C_BORDER },
            C_TEXT_SUB,
            "Làm mới",
            true,
        ),
        _ => (C_CARD, C_BORDER, C_TEXT, "", true),
    };

    let rc = dis.rcItem;
    let bg = CreateSolidBrush(host_bg);
    FillRect(dis.hDC, &rc, bg);
    let _ = DeleteObject(bg.into());

    draw_rounded_box(dis.hDC, rc.left, rc.top, rc.right, rc.bottom, 10, fill, border, 1);
    let _ = SetBkMode(dis.hDC, TRANSPARENT);
    let f = if use_sm { font_btn_sm } else { font_btn };
    let of = SelectObject(dis.hDC, f.into());
    draw_text_line(
        dis.hDC,
        label,
        rc.left + 8,
        rc.top + if pressed { 1 } else { 0 },
        rc.right - 8,
        rc.bottom,
        fg,
        DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0,
    );
    SelectObject(dis.hDC, of);
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            if wparam.0 == TIMER_AUTOCLOSE {
                let _ = DestroyWindow(hwnd);
            } else if wparam.0 == TIMER_PAK_UPDATE {
                finish_pak_update(hwnd);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let target = HWND(wparam.0 as *mut _);
            let ctrl_id = GetDlgCtrlID(target) as isize;
            let is_btn = matches!(
                ctrl_id,
                ID_BTN_INSTALL | ID_BTN_RESTORE | ID_BTN_REBUILD | ID_BTN_OCR | ID_BTN_REFRESH | ID_BTN_UID | ID_BTN_UPDATE | ID_BTN_BROWSE
            );
            let new_hover = if is_btn { Some(ctrl_id) } else { None };
            let to_repaint = {
                let mut g = APP.lock().unwrap();
                if let Some(app) = g.as_mut() {
                    if app.hovered_btn != new_hover {
                        let prev = app.hovered_btn;
                        app.hovered_btn = new_hover;
                        let mut v = Vec::new();
                        for (bid, bhwnd) in app.btn_hwnds {
                            if Some(bid) == prev || Some(bid) == new_hover {
                                v.push(bhwnd);
                            }
                        }
                        v
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            };
            for bh in to_repaint {
                let _ = InvalidateRect(Some(bh), None, false);
            }
            if is_btn {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(cur));
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, rgb(216, 226, 244));
            SetBkColor(hdc, C_INPUT_BG);
            let br = APP.lock().unwrap().as_ref().map(|a| a.brush_input).unwrap_or_default();
            LRESULT(br.0 as isize)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            draw_owner_button(dis);
            LRESULT(1)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as isize;
            let updating = APP.lock().unwrap().as_ref().is_some_and(|app| app.pending_update.is_some());
            if updating && matches!(id, ID_BTN_INSTALL | ID_BTN_RESTORE | ID_BTN_UPDATE) {
                append_log(hwnd, "[Cập nhật] Đang kiểm tra hoặc tải file .pak từ GitHub...");
                return LRESULT(0);
            }
            let game_dir = {
                let guard = APP.lock().unwrap();
                guard
                    .as_ref()
                    .map(|a| PathBuf::from(get_edit_text(a.edit_path).trim()))
                    .unwrap_or_else(|| PathBuf::from(DEFAULT_GAME_DIR))
            };
            match id {
                ID_BTN_BROWSE => {
                    if let Some(picked) = browse_for_game_folder(hwnd) {
                        let edit_path = APP.lock().unwrap().as_ref().map(|a| a.edit_path);
                        if let Some(ep) = edit_path {
                            set_win_text(ep, &picked.to_string_lossy());
                        }
                        let s = refresh_status(hwnd);
                        append_log(hwnd, &format!("[Thư mục] Đã chọn: {} ({:?})", picked.display(), s.state));
                    }
                }
                ID_BTN_UPDATE => match start_pak_update(hwnd, game_dir) {
                    Ok(()) => append_log(hwnd, "[Cập nhật] Đang kiểm tra bản .pak mới nhất trên GitHub..."),
                    Err(err) => append_log(hwnd, &format!("[Lỗi] {err}")),
                },
                ID_BTN_REFRESH => {
                    let s = refresh_status(hwnd);
                    append_log(hwnd, &format!("[Kiểm tra] {:?} | Game đang chạy: {}", s.state, s.game_running));
                }
                ID_BTN_INSTALL => {
                    match install_translation(&game_dir, &mod_build_win64_dir(), &backup_dir(), is_game_client_running()) {
                        Ok(m) => {
                            append_log(hwnd, &format!("[OK] {m}"));
                            refresh_status(hwnd);
                        }
                        Err(OpError::GameRunning) => {
                            let msg = "Game Silver Palace đang chạy! Vui lòng tắt game hoàn toàn trước khi cài bản dịch.";
                            append_log(hwnd, &format!("[Khóa an toàn] {msg}"));
                            let h = HSTRING::from(msg);
                            MessageBoxW(Some(hwnd), PCWSTR(h.as_ptr()), w!("Silver Palace Launcher"), MB_OK | MB_ICONWARNING);
                        }
                        Err(OpError::PermissionDenied) => {
                            append_log(hwnd, "[UAC] Đang yêu cầu quyền Administrator để ghi vào Program Files...");
                            match request_elevated_action(hwnd, "--apply-install", &game_dir) {
                                Ok(()) => {
                                    std::thread::sleep(std::time::Duration::from_millis(900));
                                    refresh_status(hwnd);
                                    append_log(hwnd, "[OK] Đã gửi lệnh cài đặt qua UAC. Bấm 'Làm mới' nếu cần cập nhật.");
                                }
                                Err(e) => append_log(hwnd, &format!("[Lỗi] {e}")),
                            }
                        }
                        Err(OpError::Message(e)) => append_log(hwnd, &format!("[Lỗi] {e}")),
                    }
                }
                ID_BTN_RESTORE => {
                    match restore_stock_english(&game_dir, &backup_dir(), is_game_client_running()) {
                        Ok(m) => {
                            append_log(hwnd, &format!("[OK] {m}"));
                            refresh_status(hwnd);
                        }
                        Err(OpError::GameRunning) => {
                            let msg = "Game Silver Palace đang chạy! Vui lòng tắt game hoàn toàn trước khi khôi phục bản gốc.";
                            append_log(hwnd, &format!("[Khóa an toàn] {msg}"));
                            let h = HSTRING::from(msg);
                            MessageBoxW(Some(hwnd), PCWSTR(h.as_ptr()), w!("Silver Palace Launcher"), MB_OK | MB_ICONWARNING);
                        }
                        Err(OpError::PermissionDenied) => {
                            append_log(hwnd, "[UAC] Đang yêu cầu quyền Administrator để khôi phục bản gốc...");
                            match request_elevated_action(hwnd, "--apply-restore", &game_dir) {
                                Ok(()) => {
                                    std::thread::sleep(std::time::Duration::from_millis(900));
                                    refresh_status(hwnd);
                                    append_log(hwnd, "[OK] Đã gửi lệnh khôi phục bản gốc qua UAC.");
                                }
                                Err(e) => append_log(hwnd, &format!("[Lỗi] {e}")),
                            }
                        }
                        Err(OpError::Message(e)) => append_log(hwnd, &format!("[Lỗi] {e}")),
                    }
                }
                ID_BTN_REBUILD => {
                    append_log(hwnd, "[Build] Đang đồng bộ trọn bộ bản dịch & đóng gói lại .pak...");
                    match rebuild_pak_from_ui() {
                        Ok(m) => {
                            append_log(hwnd, &format!("[OK] {m}"));
                            refresh_status(hwnd);
                        }
                        Err(e) => append_log(hwnd, &format!("[Lỗi] {e}")),
                    }
                }
                ID_BTN_UID => {
                    let now = !uid_hidden();
                    match set_uid_hidden(now) {
                        Ok(()) => {
                            append_log(hwnd, &format!(
                                "[Che UID] Đã {} che UID. Bấm 'Đồng Bộ & Build .pak' rồi cài lại để áp dụng.",
                                if now { "BẬT" } else { "TẮT" }
                            ));
                            invalidate_button(ID_BTN_UID);
                        }
                        Err(e) => append_log(hwnd, &format!("[Lỗi] Không lưu được cài đặt Che UID: {e}")),
                    }
                }
                ID_BTN_OCR => {
                    if let Some(ocr) = find_project_file("silver-palace-ocr.exe")
                        .or_else(|| find_project_file(r"target\release\silver-palace-ocr.exe"))
                    {
                        let wd = ocr.parent().unwrap_or(Path::new("."));
                        match Command::new(&ocr).current_dir(wd).spawn() {
                            Ok(_) => append_log(hwnd, "[OK] Đã mở OCR Overlay (không sửa file game)."),
                            Err(e) => append_log(hwnd, &format!("[Lỗi] Không mở được OCR Overlay: {e}")),
                        }
                    } else {
                        append_log(hwnd, "[Lỗi] Không tìm thấy silver-palace-ocr.exe cạnh Launcher.");
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (w, h) = (rc.right, rc.bottom);

            let mem_dc = CreateCompatibleDC(Some(hdc));
            let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = SelectObject(mem_dc, mem_bmp.into());

            let bg = CreateSolidBrush(C_CANVAS);
            FillRect(mem_dc, &rc, bg);
            let _ = DeleteObject(bg.into());

            let _ = SetBkMode(mem_dc, TRANSPARENT);
            let f_hero = CreateFontW(21, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
            let f_sub = CreateFontW(13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
            let f_sec = CreateFontW(13, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
            let f_val = CreateFontW(17, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));

            // 1. Hero Header Card with top Victorian Gold accent & built-in crest fallback
            draw_rounded_box(mem_dc, 20, 16, w - 20, 94, 12, C_CARD, C_BORDER, 1);
            let gold_bar = CreateSolidBrush(C_GOLD);
            FillRect(mem_dc, &RECT { left: 32, top: 16, right: w - 32, bottom: 18 }, gold_bar);
            let _ = DeleteObject(gold_bar.into());

            let (icon_hdr, snap) = {
                let g = APP.lock().unwrap();
                (g.as_ref().map(|a| a.icon_hdr).unwrap_or_default(), g.as_ref().and_then(|a| a.status.clone()))
            };
            if !icon_hdr.0.is_null() {
                let _ = DrawIconEx(mem_dc, 36, 36, icon_hdr, 38, 38, 0, None, DI_NORMAL);
            } else {
                draw_fallback_crest(mem_dc, 36, 36, 38);
            }

            let of = SelectObject(mem_dc, f_hero.into());
            draw_text_line(mem_dc, "SILVER PALACE · VIỆT HÓA LAUNCHER", 88, 30, w - 98, 54, C_GOLD, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            // Version pill badge
            draw_rounded_box(mem_dc, w - 88, 31, w - 34, 53, 10, rgb(42, 34, 18), C_GOLD_DIM, 1);
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, APP_VERSION, w - 88, 31, w - 34, 53, C_GOLD_HOVER, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            SelectObject(mem_dc, f_sub.into());
            draw_text_line(mem_dc, "Cập nhật .pak từ GitHub Releases · Cài đặt & khôi phục bản gốc tiếng Anh an toàn", 88, 58, w - 34, 78, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            // 2. Game Path Section + Recessed Input Frame
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, "THƯ MỤC CÀI GAME", 22, 106, 260, 124, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
            draw_rounded_box(mem_dc, 20, 128, w - 216, 162, 8, C_INPUT_BG, C_BORDER, 1);

            // 3. System Status Overview Card
            draw_rounded_box(mem_dc, 20, 174, w - 20, 308, 12, C_CARD, C_BORDER, 1);
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, "TRẠNG THÁI HỆ THỐNG", 36, 186, 280, 204, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
            SelectObject(mem_dc, f_sub.into());
            draw_text_line(mem_dc, "Nguồn: Kiroinotcool/silver-palace-viet-hoa", w - 340, 186, w - 36, 204, C_TEXT_MUTED, DT_RIGHT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            if let Some(st) = snap {
                let (b_txt, b_bg, b_bd, b_dot, b_fg) = match st.state {
                    ModState::VietnameseInstalled => (
                        "Đang cài Việt Hóa (.pak)",
                        rgb(13, 44, 34), rgb(30, 122, 86), rgb(52, 211, 153), rgb(110, 231, 183),
                    ),
                    ModState::StockEnglish => (
                        "Bản gốc Tiếng Anh (Sạch)",
                        rgb(16, 35, 62), rgb(47, 103, 184), rgb(96, 165, 250), rgb(147, 197, 253),
                    ),
                    ModState::PartialOrModified => (
                        "Thiếu file (Cài dở dang)",
                        rgb(51, 36, 12), rgb(179, 119, 30), rgb(251, 191, 36), rgb(253, 224, 132),
                    ),
                    ModState::GameDirMissing => (
                        "Chưa tìm thấy thư mục game",
                        rgb(51, 18, 25), rgb(180, 52, 68), rgb(248, 113, 113), rgb(252, 165, 165),
                    ),
                };
                draw_badge(mem_dc, f_sec, 36, 210, 272, 26, b_txt, b_bg, b_bd, b_dot, b_fg);

                let (g_txt, g_bg, g_bd, g_dot, g_fg) = if st.game_running {
                    ("Game đang CHẠY · Đã khóa thao tác", rgb(51, 18, 25), rgb(180, 52, 68), rgb(248, 113, 113), rgb(252, 165, 165))
                } else {
                    ("Game đã TẮT · Sẵn sàng thao tác", rgb(13, 44, 34), rgb(30, 122, 86), rgb(52, 211, 153), rgb(110, 231, 183))
                };
                draw_badge(mem_dc, f_sec, 318, 210, 272, 26, g_txt, g_bg, g_bd, g_dot, g_fg);

                let inst_val = st.installed_pak_bytes.map(|b| format!("{:.2} MB", b as f64 / 1_048_576.0)).unwrap_or_else(|| "Bản gốc EN".into());
                let built_val = st.built_pak_bytes.map(|b| format!("{:.2} MB", b as f64 / 1_048_576.0)).unwrap_or_else(|| "Chưa có".into());
                let bk_val = if st.has_backup { "Đã bảo vệ" } else { "Chưa có" };

                let mw = (w - 92) / 3;
                draw_metric_card(mem_dc, f_sub, f_val, 36, 246, mw, 50, "File .pak trong game", &inst_val, C_TEXT);
                draw_metric_card(mem_dc, f_sub, f_val, 36 + mw + 10, 246, mw, 50, "Bản build cục bộ", &built_val, C_GOLD);
                draw_metric_card(mem_dc, f_sub, f_val, 36 + (mw + 10) * 2, 246, w - 36 - (36 + (mw + 10) * 2), 50, "Sao lưu bản gốc", bk_val, if st.has_backup { rgb(110, 231, 183) } else { C_TEXT_SUB });
            }

            // 4. Group 1 Card — Người chơi (Cập nhật & Cài đặt)
            draw_rounded_box(mem_dc, 20, 320, w - 20, 446, 12, C_CARD, C_BORDER, 1);
            let stripe_gold = CreateSolidBrush(C_GOLD);
            FillRect(mem_dc, &RECT { left: 21, top: 332, right: 24, bottom: 434 }, stripe_gold);
            let _ = DeleteObject(stripe_gold.into());
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, "NGƯỜI CHƠI · CẬP NHẬT & CÀI ĐẶT", 36, 330, 380, 348, C_GOLD, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            // 5. Group 2 Card — Công cụ nâng cao (Đóng gói & Hỗ trợ)
            draw_rounded_box(mem_dc, 20, 458, w - 20, 536, 12, C_CARD_DEV, C_BORDER, 1);
            let stripe_blue = CreateSolidBrush(C_BLUE_ACCENT);
            FillRect(mem_dc, &RECT { left: 21, top: 470, right: 24, bottom: 524 }, stripe_blue);
            let _ = DeleteObject(stripe_blue.into());
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, "CÔNG CỤ NÂNG CAO · ĐÓNG GÓI & HỖ TRỢ", 36, 468, 420, 486, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

            // 6. Activity Log Frame
            SelectObject(mem_dc, f_sec.into());
            draw_text_line(mem_dc, "NHẬT KÝ HOẠT ĐỘNG", 22, 548, 260, 566, C_TEXT_SUB, DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);
            draw_rounded_box(mem_dc, 20, 570, w - 20, h - 16, 10, C_INPUT_BG, C_BORDER, 1);

            SelectObject(mem_dc, of);
            let _ = DeleteObject(f_hero.into());
            let _ = DeleteObject(f_sub.into());
            let _ = DeleteObject(f_sec.into());
            let _ = DeleteObject(f_val.into());

            let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(mem_bmp.into());
            let _ = DeleteDC(mem_dc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), TIMER_AUTOCLOSE);
            let _ = KillTimer(Some(hwnd), TIMER_PAK_UPDATE);
            if let Some(app) = APP.lock().unwrap().take() {
                let _ = DeleteObject(app.brush_input.into());
                let _ = DeleteObject(app.font_ui.into());
                let _ = DeleteObject(app.font_btn.into());
                let _ = DeleteObject(app.font_btn_sm.into());
                let _ = DeleteObject(app.font_mono.into());
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_owner_btn(parent: HWND, hinst: HINSTANCE, id: isize, x: i32, y: i32, w: i32, h: i32) -> HWND {
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_OWNERDRAW as u32),
            x, y, w, h,
            Some(parent),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _)),
            Some(hinst),
            None,
        )
        .expect("CreateWindowExW owner button failed")
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.len() >= 2 && matches!(args[0].as_str(), "--apply-install" | "--apply-restore" | "--apply-pak-update") {
        let gd = PathBuf::from(&args[1]);
        let res = match args[0].as_str() {
            "--apply-install" => install_translation(&gd, &mod_build_win64_dir(), &backup_dir(), is_game_client_running()),
            "--apply-restore" => restore_stock_english(&gd, &backup_dir(), is_game_client_running()),
            _ => pak_update::update_latest(&gd),
        };
        let (title, body, icon) = match res {
            Ok(msg) => ("Hoàn tất — Silver Palace Launcher", msg, MB_OK | MB_ICONINFORMATION),
            Err(OpError::GameRunning) => ("Cảnh báo", "Game đang chạy, vui lòng tắt game trước.".into(), MB_OK | MB_ICONWARNING),
            Err(OpError::PermissionDenied) => ("Lỗi quyền", "Vẫn bị từ chối quyền ghi vào thư mục game.".into(), MB_OK | MB_ICONWARNING),
            Err(OpError::Message(e)) => ("Lỗi", e, MB_OK | MB_ICONWARNING),
        };
        let th = HSTRING::from(title);
        let bh = HSTRING::from(body);
        unsafe {
            MessageBoxW(None, PCWSTR(bh.as_ptr()), PCWSTR(th.as_ptr()), icon);
        }
        return;
    }

    let self_test_report: Option<PathBuf> = if args.first().map(String::as_str) == Some("--self-test") {
        Some(args.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("manager_selftest.txt")))
    } else {
        None
    };

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let class = w!("SilverPalaceLauncherDarkWnd");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(hinst), PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let win_w = 760;
        let win_h = 740;
        let x = (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2;

        let hwnd = CreateWindowExW(
            Default::default(),
            class,
            w!("Silver Palace · Việt Hóa Launcher v1.1"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            x, y, win_w, win_h,
            None, None, Some(hinst), None,
        )
        .expect("CreateWindowExW main failed");

        let dark_mode: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_mode as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        let icon_hdr = LoadImageW(Some(hinst), PCWSTR(1 as *const u16), IMAGE_ICON, 38, 38, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default();
        let brush_input = CreateSolidBrush(C_INPUT_BG);
        let font_ui = CreateFontW(15, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
        let font_btn = CreateFontW(15, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
        let font_btn_sm = CreateFontW(14, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Segoe UI"));
        let font_mono = CreateFontW(13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, w!("Consolas"));

        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let cw = client.right;
        let ch = client.bottom;

        // Game path input + Browse + Refresh
        let default_path = HSTRING::from(DEFAULT_GAME_DIR);
        let edit_path = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(default_path.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            30, 136, cw - 256, 20,
            Some(hwnd),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT_PATH as *mut _)),
            Some(hinst),
            None,
        )
        .expect("CreateWindowExW edit_path failed");
        SendMessageW(edit_path, WM_SETFONT, Some(WPARAM(font_ui.0 as usize)), Some(LPARAM(1)));

        let b_browse = create_owner_btn(hwnd, hinst, ID_BTN_BROWSE, cw - 208, 128, 92, 34);
        let b_refresh = create_owner_btn(hwnd, hinst, ID_BTN_REFRESH, cw - 108, 128, 88, 34);

        // Group 1 (Người chơi): Full-width Update + 2-column Install / Restore
        let inner_w = cw - 72;
        let b_update = create_owner_btn(hwnd, hinst, ID_BTN_UPDATE, 36, 352, inner_w, 40);
        let bw2 = (inner_w - 10) / 2;
        let b_install = create_owner_btn(hwnd, hinst, ID_BTN_INSTALL, 36, 400, bw2, 36);
        let b_restore = create_owner_btn(hwnd, hinst, ID_BTN_RESTORE, 36 + bw2 + 10, 400, inner_w - bw2 - 10, 36);

        // Group 2 (Công cụ nâng cao): 3-column Build / Che UID / OCR
        let bw3 = (inner_w - 20) / 3;
        let b_rebuild = create_owner_btn(hwnd, hinst, ID_BTN_REBUILD, 36, 490, bw3, 36);
        let b_uid = create_owner_btn(hwnd, hinst, ID_BTN_UID, 36 + bw3 + 10, 490, bw3, 36);
        let b_ocr = create_owner_btn(hwnd, hinst, ID_BTN_OCR, 36 + (bw3 + 10) * 2, 490, inner_w - 2 * (bw3 + 10), 36);

        // Activity log console
        let edit_log = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
            30, 578, cw - 60, (ch - 602).max(60),
            Some(hwnd),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT_LOG as *mut _)),
            Some(hinst),
            None,
        )
        .expect("CreateWindowExW edit_log failed");
        SendMessageW(edit_log, WM_SETFONT, Some(WPARAM(font_mono.0 as usize)), Some(LPARAM(1)));

        *APP.lock().unwrap() = Some(AppHandles {
            edit_path,
            edit_log,
            btn_hwnds: [
                (ID_BTN_INSTALL, b_install),
                (ID_BTN_RESTORE, b_restore),
                (ID_BTN_REBUILD, b_rebuild),
                (ID_BTN_OCR, b_ocr),
                (ID_BTN_REFRESH, b_refresh),
                (ID_BTN_UID, b_uid),
                (ID_BTN_UPDATE, b_update),
                (ID_BTN_BROWSE, b_browse),
            ],
            hovered_btn: None,
            icon_hdr,
            brush_input,
            font_ui,
            font_btn,
            font_btn_sm,
            font_mono,
            status: None,
            log_text: String::new(),
            pending_update: None,
        });

        let snap = refresh_status(hwnd);
        append_log(hwnd, &format!("[Sẵn sàng] Silver Palace Việt Hóa Launcher {APP_VERSION}"));
        append_log(hwnd, &format!("[Sao lưu] {}", backup_dir().display()));
        append_log(hwnd, &format!("[Trạng thái] {:?} | Game đang chạy: {}", snap.state, snap.game_running));

        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);

        if let Some(report_path) = self_test_report {
            let report = format!(
                "self_test=ok\nversion={APP_VERSION}\nstate={:?}\ngame_running={}\ninstalled_pak_bytes={:?}\nbuilt_pak_bytes={:?}\nhas_backup={}\n",
                snap.state, snap.game_running, snap.installed_pak_bytes, snap.built_pak_bytes, snap.has_backup
            );
            let _ = fs::write(report_path, report);
            SetTimer(Some(hwnd), TIMER_AUTOCLOSE, 2500, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_restore_and_running_guard_work() {
        let tmp = env::temp_dir().join(format!("sp_mgr_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let game_dir = tmp.join("game");
        let win64 = game_win64_dir(&game_dir);
        let mod_build = tmp.join("mod_build");
        let bk = tmp.join("backup");
        fs::create_dir_all(&win64).unwrap();
        fs::create_dir_all(&mod_build).unwrap();
        fs::write(mod_build.join(PAK_NAME), b"FAKE_PAK_BYTES").unwrap();
        fs::write(mod_build.join(LOADER_DLL), b"FAKE_DLL").unwrap();

        assert_eq!(inspect_status(&game_dir, &mod_build, &bk, false).state, ModState::StockEnglish);
        assert_eq!(install_translation(&game_dir, &mod_build, &bk, true), Err(OpError::GameRunning));
        assert_eq!(restore_stock_english(&game_dir, &bk, true), Err(OpError::GameRunning));

        assert!(install_translation(&game_dir, &mod_build, &bk, false).is_ok());
        let s1 = inspect_status(&game_dir, &mod_build, &bk, false);
        assert_eq!(s1.state, ModState::VietnameseInstalled);
        assert_eq!(s1.installed_pak_bytes, Some(14));

        assert!(restore_stock_english(&game_dir, &bk, false).is_ok());
        assert_eq!(inspect_status(&game_dir, &mod_build, &bk, false).state, ModState::StockEnglish);
        assert!(bk.join(PAK_NAME).exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
