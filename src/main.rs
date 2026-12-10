#![windows_subsystem = "windows"]

mod dxgi;
mod mesh3d;
mod render;
mod sim;
mod sprites;
mod win32;

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};

use dxgi::DxgiPresenter;
use render::{create_fish_tray_icon, Renderer};
use sim::{Settings, Theme, World};
use win32::*;

const TIMER_FRAME: usize = 1;
const TIMER_AUTOPAUSE: usize = 2;
const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1001;

// Menu command IDs
const CMD_PAUSE: usize = 2001;
const CMD_FEED: usize = 2002;
const CMD_RESTOCK: usize = 2003;
const CMD_MODE_WALLPAPER: usize = 2010;
const CMD_MODE_WINDOWED: usize = 2011;
const CMD_MODE_FULLSCREEN: usize = 2012;
const CMD_THEME_KOI: usize = 2100;
const CMD_THEME_REEF: usize = 2101;
const CMD_THEME_LAGOON: usize = 2102;
const CMD_THEME_INK: usize = 2103;
const CMD_FISH_10: usize = 2210;
const CMD_FISH_20: usize = 2220;
const CMD_FISH_30: usize = 2230;
const CMD_FISH_40: usize = 2240;
const CMD_FPS_15: usize = 2315;
const CMD_FPS_24: usize = 2324;
const CMD_FPS_30: usize = 2330;
const CMD_FPS_60: usize = 2360;
const CMD_MOUSE: usize = 2401;
const CMD_AUTOPAUSE: usize = 2402;
const CMD_AUTOSTART: usize = 2403;
const CMD_EXIT: usize = 2999;

#[derive(Copy, Clone, PartialEq, Eq)]
enum DisplayMode {
    Wallpaper,
    Windowed,
    Fullscreen,
}

struct AppState {
    hwnd: HWND,
    tray_hwnd: HWND,
    tray_icon: HICON,
    mouse_hook: HHOOK,
    display_mode: DisplayMode,
    started_preview: bool,
    workerw_mode: bool,
    preview_mode: bool,
    dxgi: Option<DxgiPresenter>,
    logged_first_frame: bool,
    settings: Settings,
    world: World,
    renderer: Renderer,
    user_paused: bool,
    auto_paused: bool,
    prev_lbutton: bool,
    last_w: i32,
    last_h: i32,
    render_w: i32,
    render_h: i32,
    last_qpc: i64,
    qpc_freq: f64,
}

static PAD_DRAGGING: AtomicBool = AtomicBool::new(false);
static PAD_HOOK_OWNED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

/// Caps internal software framebuffer at ~1.35M pixels (preserving exact aspect ratio)
/// so the DXGI Flip-Model SwapChain hardware-scales smoothly to 1920x1200, 4K, or multi-monitor
/// at full selected FPS with minimal CPU, RAM, and battery usage!
fn compute_render_size(win_w: i32, win_h: i32) -> (i32, i32) {
    let w = win_w.max(320) as f64;
    let h = win_h.max(240) as f64;
    let max_pixels = 1_350_000.0;
    let cur_pixels = w * h;
    if cur_pixels <= max_pixels {
        (win_w.max(320), win_h.max(240))
    } else {
        let scale = (max_pixels / cur_pixels).sqrt();
        let rw = ((w * scale) as i32).max(320) & !1;
        let rh = ((h * scale) as i32).max(240) & !1;
        (rw, rh)
    }
}

fn qpc_now() -> i64 {
    let mut v = 0i64;
    unsafe { QueryPerformanceCounter(&mut v); }
    v
}

fn qpc_freq() -> f64 {
    let mut f = 1i64;
    unsafe { QueryPerformanceFrequency(&mut f); }
    f.max(1) as f64
}

fn main() {
    let preview_mode = std::env::args().any(|a| a == "--preview" || a == "-p");
    let workerw_mode = std::env::args().any(|a| a == "--workerw");

    unsafe {
        // Sharp 1:1 native pixels on 125% / 150% / 200% Windows 11 scaling
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single-instance check (skip in preview mode so user can preview anytime)
    let mutex = if !preview_mode {
        let name = wide("Local\\FishezLiveWallpaperMutex");
        let h = unsafe { CreateMutexW(null_mut(), 0, name.as_ptr()) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if !h.is_null() {
                unsafe { CloseHandle(h); }
            }
            return;
        }
        h
    } else {
        null_mut()
    };

    let hinstance = unsafe { GetModuleHandleW(null()) };
    let settings = Settings::load();

    // Register wallpaper window class
    let cls_wall = wide("FishezWallpaperClass");
    let cls_tray = wide("FishezTrayHostClass");
    let cursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };

    let wc_wall = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wall_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: cursor,
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_wall.as_ptr(),
        hIconSm: null_mut(),
    };
    let wc_tray = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(tray_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: cursor,
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_tray.as_ptr(),
        hIconSm: null_mut(),
    };
    unsafe {
        RegisterClassExW(&wc_wall);
        RegisterClassExW(&wc_tray);
    }

    // Determine initial bounds
    let (init_w, init_h) = if preview_mode {
        (1280, 720)
    } else {
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        if vw > 0 && vh > 0 { (vw, vh) } else { (1920, 1080) }
    };

    let title = wide("Fishez Live Wallpaper");
    // Match SHELLDLL_DefView's WS_EX_LAYERED (0x80000) before SetParent so Win32 preserves it
    // on cross-process reparenting to Progman (WS_EX_NOREDIRECTIONBITMAP).
    let (style, ex_style) = if preview_mode {
        (WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0)
    } else if workerw_mode {
        (WS_POPUP | WS_CLIPSIBLINGS, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
    } else {
        (WS_POPUP | WS_CLIPSIBLINGS, WS_EX_LAYERED)
    };

    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            cls_wall.as_ptr(),
            title.as_ptr(),
            style,
            if preview_mode { 120 } else { 0 },
            if preview_mode { 80 } else { 0 },
            init_w,
            init_h,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        write_diag(&format!("CreateWindowExW FAILED err={}\n", unsafe { GetLastError() }));
        return;
    }

    // Attach behind Windows 11 desktop icons (unless --preview)
    let attached = if preview_mode {
        false
    } else {
        attach_to_desktop(hwnd, init_w, init_h, workerw_mode)
    };

    // If desktop attachment wasn't possible (e.g. non-interactive session), fall back to normal window
    let actual_preview = preview_mode || !attached;
    if actual_preview && !preview_mode {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as isize);
            SetWindowPos(hwnd, null_mut(), 120, 80, 1280, 720, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
        }
    }

    // Dedicated hidden window for system tray icon & context menu
    let tray_hwnd = unsafe {
        CreateWindowExW(
            0,
            cls_tray.as_ptr(),
            title.as_ptr(),
            0,
            0, 0, 0, 0,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        )
    };

    let tray_icon = create_fish_tray_icon();
    add_tray_icon(tray_hwnd, tray_icon);

    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc); }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let (rw, rh) = compute_render_size(cw, ch);
    let seed = unsafe { GetTickCount64() } ^ 0x5EED_F154_1234;
    let world = World::new(rw, rh, settings.fish_count, seed);
    let renderer = Renderer::new(hwnd, rw, rh, settings.theme);

    let dxgi = match DxgiPresenter::new(hwnd, rw, rh) {
        Ok(p) => {
            append_diag(&format!("dxgi_init ok=true win={}x{} render={}x{}\n", cw, ch, rw, rh));
            Some(p)
        }
        Err(hr) => {
            append_diag(&format!("dxgi_init ok=false hr=0x{:08X}\n", hr as u32));
            None
        }
    };

    let fps_ms = (1000 / settings.target_fps.max(10)).max(15);

    let mouse_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, mouse_ll_proc, hinstance, 0) };

    APP.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            hwnd,
            tray_hwnd,
            tray_icon,
            mouse_hook,
            display_mode: if actual_preview { DisplayMode::Windowed } else { DisplayMode::Wallpaper },
            started_preview: preview_mode,
            workerw_mode,
            preview_mode: actual_preview,
            dxgi,
            logged_first_frame: false,
            settings,
            world,
            renderer,
            user_paused: false,
            auto_paused: false,
            prev_lbutton: false,
            last_w: cw,
            last_h: ch,
            render_w: rw,
            render_h: rh,
            last_qpc: qpc_now(),
            qpc_freq: qpc_freq(),
        });
    });

    unsafe {
        ShowWindow(hwnd, if actual_preview { SW_SHOW } else { SW_SHOWNOACTIVATE });
        UpdateWindow(hwnd);
        SetTimer(hwnd, TIMER_FRAME, fps_ms, null_mut());
        SetTimer(hwnd, TIMER_AUTOPAUSE, 600, null_mut());
    }

    // Render first frame immediately
    step_and_render();

    // Standard message loop: sleeps cleanly in kernel between timer ticks
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Cleanup (unhook mouse hook & save fish lifecycle + glass algae state before exiting!)
    APP.with(|cell| {
        if let Some(mut st) = cell.borrow_mut().take() {
            st.world.save_state();
            remove_tray_icon(st.tray_hwnd);
            unsafe {
                if !st.mouse_hook.is_null() {
                    UnhookWindowsHookEx(st.mouse_hook);
                }
                if !st.tray_icon.is_null() {
                    DestroyIcon(st.tray_icon);
                }
                if !st.tray_hwnd.is_null() {
                    DestroyWindow(st.tray_hwnd);
                }
            }
        }
    });

    if !actual_preview {
        // Refresh desktop so static wallpaper repaints cleanly
        unsafe {
            let progman = FindWindowW(wide("Progman").as_ptr(), null());
            if !progman.is_null() {
                InvalidateRect(progman, null(), 1);
            }
        }
    }

    if !mutex.is_null() {
        unsafe { CloseHandle(mutex); }
    }
}

/// Attaches `hwnd` behind Windows 11 / 10 desktop icons.
/// Handles BOTH Windows 11 24H2/25H2/26H2 raised-desktop (`SHELLDLL_DefView` inside `Progman`)
/// AND classic Windows 10 / 11 <=23H2 (`SHELLDLL_DefView` inside a top-level `WorkerW`).
fn attach_to_desktop(hwnd: HWND, width: i32, height: i32, workerw_mode: bool) -> bool {
    let mut diag = String::new();
    unsafe {
        let progman_cls = wide("Progman");
        let defview_cls = wide("SHELLDLL_DefView");
        let workerw_cls = wide("WorkerW");

        let progman = FindWindowW(progman_cls.as_ptr(), null());
        diag.push_str(&format!("progman={:?}\n", progman));
        if progman.is_null() {
            write_diag(&diag);
            return false;
        }

        // Ask Explorer to spawn/ensure the desktop WorkerW layer
        let mut result: usize = 0;
        SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut result);

        let mut prc = RECT::default();
        GetClientRect(progman, &mut prc);
        let pw = (prc.right - prc.left).max(width);
        let ph = (prc.bottom - prc.top).max(height);
        diag.push_str(&format!("progman_rect={}x{} virt={}x{}\n", pw, ph, width, height));

        // Case A: Windows 11 24H2 / 25H2 / 26H2 raised desktop
        // SHELLDLL_DefView is a direct child of Progman.
        let defview_in_progman = FindWindowExW(progman, null_mut(), defview_cls.as_ptr(), null());
        let child_workerw = FindWindowExW(progman, null_mut(), workerw_cls.as_ptr(), null());
        diag.push_str(&format!("defview_in_progman={:?} child_workerw={:?}\n", defview_in_progman, child_workerw));

        if !defview_in_progman.is_null() {
            if workerw_mode && !child_workerw.is_null() {
                let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                let new_style = (cur_style & !WS_POPUP) | WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
                let prev_parent = SetParent(hwnd, child_workerw);
                let pos1 = SetWindowPos(hwnd, null_mut(), 0, 0, pw, ph, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
                diag.push_str(&format!("mode=ChildOfWorkerW hwnd={:?} prev_parent={:?} pos={}\n", hwnd, prev_parent, pos1));
                dump_children(progman, &mut diag);
                write_diag(&diag);
                return true;
            }
            // 1. Set opaque layered attribute (required by DWM for DXGI under Progman WS_EX_NOREDIRECTIONBITMAP)
            let lwa = SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);

            // 2. Convert to WS_CHILD and reparent to Progman (keeping WS_EX_LAYERED from CreateWindowExW)
            let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let new_style = (cur_style & !WS_POPUP) | WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

            let prev_parent = SetParent(hwnd, progman);

            // 3. Sandwich between SHELLDLL_DefView (icons) and WorkerW (static wallpaper)
            let pos1 = SetWindowPos(
                hwnd,
                defview_in_progman,
                0,
                0,
                pw,
                ph,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );

            let mut pos2 = 0;
            if !child_workerw.is_null() && child_workerw != hwnd {
                pos2 = SetWindowPos(
                    child_workerw,
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }

            diag.push_str(&format!(
                "mode=Win11_24H2_Progman_DXGI hwnd={:?} lwa={} prev_parent={:?} pos_hwnd={} pos_workerw={}\n",
                hwnd, lwa, prev_parent, pos1, pos2
            ));
            dump_children(progman, &mut diag);
            write_diag(&diag);
            return true;
        }

        // Case B: Classic Windows 10 / Windows 11 <= 23H2
        let mut target_workerw: HWND = null_mut();
        EnumWindows(enum_find_workerw, (&mut target_workerw as *mut HWND) as LPARAM);
        diag.push_str(&format!("classic_workerw={:?}\n", target_workerw));
        if !target_workerw.is_null() {
            let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let new_style = (cur_style & !WS_POPUP) | WS_CHILD | WS_VISIBLE;
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
            let prev_parent = SetParent(hwnd, target_workerw);
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            diag.push_str(&format!("mode=Classic_WorkerW prev_parent={:?}\n", prev_parent));
            write_diag(&diag);
            return true;
        }

        // Fallback: child WorkerW inside Progman
        if !child_workerw.is_null() {
            let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let new_style = (cur_style & !WS_POPUP) | WS_CHILD | WS_VISIBLE;
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
            SetParent(hwnd, child_workerw);
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            SetWindowPos(hwnd, null_mut(), 0, 0, pw, ph, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
            diag.push_str("mode=Fallback_ChildWorkerW\n");
            write_diag(&diag);
            return true;
        }

        diag.push_str("mode=FAILED\n");
        write_diag(&diag);
        false
    }
}

fn write_diag(_text: &str) {}

fn append_diag(_text: &str) {}

unsafe fn dump_children(parent: HWND, out: &mut String) {
    out.push_str("children_z_order:\n");
    let mut cur = GetWindow(parent, GW_CHILD);
    let mut idx = 0;
    while !cur.is_null() && idx < 20 {
        let mut cls = [0u16; 64];
        let len = GetClassNameW(cur, cls.as_mut_ptr(), cls.len() as i32);
        let name = if len > 0 {
            String::from_utf16_lossy(&cls[..len as usize])
        } else {
            String::from("?")
        };
        let mut r = RECT::default();
        GetWindowRect(cur, &mut r);
        let vis = IsWindowVisible(cur);
        let st = GetWindowLongPtrW(cur, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
        out.push_str(&format!(
            "  [{}] {:?} cls={} vis={} rect=({},{},{},{}) st=0x{:X} ex=0x{:X}\n",
            idx, cur, name, vis, r.left, r.top, r.right, r.bottom, st, ex
        ));
        cur = GetWindow(cur, GW_HWNDNEXT);
        idx += 1;
    }
}

unsafe extern "system" fn enum_find_workerw(top: HWND, lparam: LPARAM) -> BOOL {
    let defview_cls = wide("SHELLDLL_DefView");
    let workerw_cls = wide("WorkerW");
    let defview = FindWindowExW(top, null_mut(), defview_cls.as_ptr(), null());
    if !defview.is_null() {
        let sibling = FindWindowExW(null_mut(), top, workerw_cls.as_ptr(), null());
        if !sibling.is_null() {
            let out = lparam as *mut HWND;
            *out = sibling;
            return 0; // stop
        }
    }
    1
}

/// Returns true when the desktop itself is the active foreground window.
fn is_desktop_foreground(self_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == self_hwnd {
            return true;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
        if len > 0 {
            let name = String::from_utf16_lossy(&cls[..len as usize]);
            return matches!(name.as_str(), "Progman" | "WorkerW" | "SHELLDLL_DefView");
        }
        false
    }
}

/// Returns true if a maximized or fullscreen application is covering the desktop.
/// Multi-monitor aware: on single monitor pauses on any maximized/fullscreen window;
/// on multi-monitor only pauses if the foreground window spans the virtual desktop.
fn is_desktop_covered(self_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == self_hwnd || IsWindowVisible(fg) == 0 {
            return false;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
        if len > 0 {
            let name = String::from_utf16_lossy(&cls[..len as usize]);
            if matches!(
                name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow"
            ) {
                return false;
            }
        }
        let monitors = GetSystemMetrics(SM_CMONITORS).max(1);
        if monitors <= 1 && IsZoomed(fg) != 0 {
            return true;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r) != 0 {
            let sw = if monitors <= 1 {
                GetSystemMetrics(SM_CXSCREEN)
            } else {
                GetSystemMetrics(SM_CXVIRTUALSCREEN)
            };
            let sh = if monitors <= 1 {
                GetSystemMetrics(SM_CYSCREEN)
            } else {
                GetSystemMetrics(SM_CYVIRTUALSCREEN)
            };
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            if sw > 0 && sh > 0 && w >= (sw * 95) / 100 && h >= (sh * 95) / 100 {
                return true;
            }
        }
        false
    }
}

/// Switches live between Desktop Live Wallpaper, resizable Windowed mode, and borderless Fullscreen!
/// IMPORTANT: Never holds `APP` RefCell borrow across Win32 `SetWindowPos` / `ShowWindow` calls
/// because Windows synchronously dispatches `WM_SIZE` & `WM_PAINT` into `wall_wnd_proc`!
fn switch_display_mode_outer(target: DisplayMode) {
    let info = APP.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else { return None };
        let st = borrow.as_mut()?;
        st.world.mag_pad.dragging = false;
        PAD_DRAGGING.store(false, Ordering::SeqCst);
        PAD_HOOK_OWNED.store(false, Ordering::SeqCst);
        Some((st.hwnd, st.display_mode, st.workerw_mode))
    });
    let Some((hwnd, cur_mode, workerw_mode)) = info else { return };

    if cur_mode == target {
        if target != DisplayMode::Wallpaper {
            unsafe { SetForegroundWindow(hwnd); }
        }
        return;
    }

    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), null());
        match target {
            DisplayMode::Wallpaper => {
                let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1920);
                let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1080);
                let ex = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32) | WS_EX_LAYERED;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPSIBLINGS) as isize);
                if attach_to_desktop(hwnd, vw, vh, workerw_mode) {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    APP.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                st.display_mode = DisplayMode::Wallpaper;
                                st.preview_mode = false;
                                st.last_w = 0;
                            }
                        }
                    });
                    sync_display_bounds_outer();
                }
            }
            DisplayMode::Windowed => {
                SetParent(hwnd, null_mut());
                if !progman.is_null() {
                    InvalidateRect(progman, null(), 1);
                }
                let ex = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
                    & !(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                if (ex & WS_EX_LAYERED) != 0 {
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                }
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as isize);
                let sw = GetSystemMetrics(SM_CXSCREEN).max(1280);
                let sh = GetSystemMetrics(SM_CYSCREEN).max(720);
                let ww = 1280.min(sw - 80).max(640);
                let wh = 720.min(sh - 80).max(400);
                let wx = (sw - ww) / 2;
                let wy = (sh - wh) / 2;
                APP.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.display_mode = DisplayMode::Windowed;
                            st.preview_mode = true;
                            st.auto_paused = false;
                        }
                    }
                });
                SetWindowPos(hwnd, HWND_TOP, wx, wy, ww, wh, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
                let mut rc = RECT::default();
                GetClientRect(hwnd, &mut rc);
                let cw = (rc.right - rc.left).max(320);
                let ch = (rc.bottom - rc.top).max(240);
                APP.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.last_w = cw;
                            st.last_h = ch;
                            let (rw, rh) = compute_render_size(cw, ch);
                            st.render_w = rw;
                            st.render_h = rh;
                            st.world.resize(rw, rh);
                            st.renderer.resize(st.hwnd, rw, rh, st.settings.theme);
                            if let Some(ref mut dxgi) = st.dxgi {
                                dxgi.resize(rw, rh);
                            }
                        }
                    }
                });
            }
            DisplayMode::Fullscreen => {
                SetParent(hwnd, null_mut());
                if !progman.is_null() {
                    InvalidateRect(progman, null(), 1);
                }
                let ex = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
                    & !(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                if (ex & WS_EX_LAYERED) != 0 {
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                }
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as isize);
                let sw = GetSystemMetrics(SM_CXSCREEN).max(1280);
                let sh = GetSystemMetrics(SM_CYSCREEN).max(720);
                APP.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.display_mode = DisplayMode::Fullscreen;
                            st.preview_mode = true;
                            st.auto_paused = false;
                        }
                    }
                });
                SetWindowPos(hwnd, HWND_TOP, 0, 0, sw, sh, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
                APP.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.last_w = sw;
                            st.last_h = sh;
                            let (rw, rh) = compute_render_size(sw, sh);
                            st.render_w = rw;
                            st.render_h = rh;
                            st.world.resize(rw, rh);
                            st.renderer.resize(st.hwnd, rw, rh, st.settings.theme);
                            if let Some(ref mut dxgi) = st.dxgi {
                                dxgi.resize(rw, rh);
                            }
                        }
                    }
                });
            }
        }
    }
}

/// Safe wrapper for sync_display_bounds that never holds APP borrow across SetWindowPos!
fn sync_display_bounds_outer() {
    let snap = APP.with(|cell| {
        let Ok(b) = cell.try_borrow() else { return None };
        let st = b.as_ref()?;
        if st.preview_mode { return None; }
        Some((st.hwnd, st.last_w, st.last_h))
    });
    let Some((hwnd, last_w, last_h)) = snap else { return };
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), null());
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let (tw, th) = if !progman.is_null() {
            let mut prc = RECT::default();
            GetClientRect(progman, &mut prc);
            ((prc.right - prc.left).max(vw), (prc.bottom - prc.top).max(vh))
        } else {
            (vw, vh)
        };
        if tw != last_w || th != last_h {
            if !progman.is_null() {
                let defview = FindWindowExW(progman, null_mut(), wide("SHELLDLL_DefView").as_ptr(), null());
                let cworker = FindWindowExW(progman, null_mut(), wide("WorkerW").as_ptr(), null());
                if !defview.is_null() {
                    SetWindowPos(hwnd, defview, 0, 0, tw, th, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
                    if !cworker.is_null() && cworker != hwnd {
                        SetWindowPos(cworker, hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                } else {
                    SetWindowPos(hwnd, null_mut(), 0, 0, tw, th, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            } else {
                SetWindowPos(hwnd, null_mut(), 0, 0, tw, th, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.last_w = tw;
                        st.last_h = th;
                        let (rw, rh) = compute_render_size(tw, th);
                        st.render_w = rw;
                        st.render_h = rh;
                        st.world.resize(rw, rh);
                        st.renderer.resize(st.hwnd, rw, rh, st.settings.theme);
                        if let Some(ref mut dxgi) = st.dxgi {
                            dxgi.resize(rw, rh);
                        }
                    }
                }
            });
        }
    }
}

/// Low-level mouse hook: cleanly swallows clicks ONLY while grabbing/dragging the magnetic cleaning pad
/// so scrubbing the aquarium glass NEVER selects desktop icons, drags shortcuts, or opens context menus!
/// Uses lock-free atomics so WM_LBUTTONUP can NEVER be missed even if a frame is mid-render!
unsafe extern "system" fn mouse_ll_proc(n_code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if n_code >= 0 && lparam != 0 {
        let msg = wparam as u32;
        let info = &*(lparam as *const MSLLHOOKSTRUCT);

        // Lock-free release FIRST: guarantees releasing mouse/touch ALWAYS lets go of the cleaner!
        if msg == WM_LBUTTONUP {
            let was_dragging = PAD_DRAGGING.swap(false, Ordering::SeqCst);
            let was_hook_owned = PAD_HOOK_OWNED.swap(false, Ordering::SeqCst);
            if was_dragging {
                APP.with(|cell| {
                    if let Ok(mut borrow) = cell.try_borrow_mut() {
                        if let Some(st) = borrow.as_mut() {
                            st.world.mag_pad.dragging = false;
                            st.prev_lbutton = false;
                            st.world.save_state();
                        }
                    }
                });
                if was_hook_owned {
                    return 1;
                }
            }
            return CallNextHookEx(null_mut(), n_code, wparam, lparam);
        }

        // Lock-free block of accidental right/middle clicks while dragging the magnetic pad!
        if matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP) {
            if PAD_DRAGGING.load(Ordering::SeqCst) {
                return 1;
            }
            return CallNextHookEx(null_mut(), n_code, wparam, lparam);
        }

        let mut swallow = false;
        APP.with(|cell| {
            let Ok(mut borrow) = cell.try_borrow_mut() else { return };
            let Some(st) = borrow.as_mut() else { return };
            if !st.settings.mouse_interact || st.user_paused || st.auto_paused {
                return;
            }
            let mut pt = info.pt;
            ScreenToClient(st.hwnd, &mut pt);
            let sx = (st.render_w as f32) / (st.last_w.max(1) as f32);
            let sy = (st.render_h as f32) / (st.last_h.max(1) as f32);
            let mx = pt.x as f32 * sx;
            let my = pt.y as f32 * sy;

            let active_surface = match st.display_mode {
                DisplayMode::Wallpaper => is_desktop_foreground(st.hwnd),
                DisplayMode::Windowed | DisplayMode::Fullscreen => GetForegroundWindow() == st.hwnd,
            };

            match msg {
                WM_LBUTTONDOWN => {
                    if active_surface && st.world.is_point_on_pad(mx, my) {
                        st.world.mag_pad.dragging = true;
                        PAD_DRAGGING.store(true, Ordering::SeqCst);
                        PAD_HOOK_OWNED.store(true, Ordering::SeqCst);
                        st.world.mag_pad.grab_ox = st.world.mag_pad.x - mx;
                        st.world.mag_pad.grab_oy = st.world.mag_pad.y - my;
                        st.world.scrub_algae_at(st.world.mag_pad.x, st.world.mag_pad.y);
                        st.prev_lbutton = true;
                        swallow = true;
                    }
                }
                WM_MOUSEMOVE => {
                    if PAD_DRAGGING.load(Ordering::SeqCst) && st.world.mag_pad.dragging {
                        let nx = (mx + st.world.mag_pad.grab_ox).clamp(32.0, st.world.width - 32.0);
                        let ny = (my + st.world.mag_pad.grab_oy).clamp(48.0, st.world.height - 50.0);
                        st.world.mag_pad.x = nx;
                        st.world.mag_pad.y = ny;
                        st.world.scrub_algae_at(nx, ny);
                    }
                }
                _ => {}
            }
        });
        if swallow {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), n_code, wparam, lparam)
}

/// Checks if monitors were added, removed, or resized, and dynamically stretches the aquarium
/// across the full virtual desktop (re-syncing Progman Z-order if Explorer rebuilt it).
fn sync_display_bounds(st: &mut AppState) {
    if st.preview_mode {
        return;
    }
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), null());
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let (tw, th) = if !progman.is_null() {
            let mut prc = RECT::default();
            GetClientRect(progman, &mut prc);
            let pw = (prc.right - prc.left).max(vw);
            let ph = (prc.bottom - prc.top).max(vh);
            (pw, ph)
        } else {
            (vw, vh)
        };

        if tw != st.last_w || th != st.last_h {
            st.last_w = tw;
            st.last_h = th;
            // Re-ensure clean Z-order behind SHELLDLL_DefView & ahead of WorkerW after display change
            if !progman.is_null() {
                let defview = FindWindowExW(progman, null_mut(), wide("SHELLDLL_DefView").as_ptr(), null());
                let cworker = FindWindowExW(progman, null_mut(), wide("WorkerW").as_ptr(), null());
                if !defview.is_null() {
                    SetWindowPos(
                        st.hwnd,
                        defview,
                        0,
                        0,
                        tw,
                        th,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                    );
                    if !cworker.is_null() && cworker != st.hwnd {
                        SetWindowPos(cworker, st.hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                } else {
                    SetWindowPos(st.hwnd, null_mut(), 0, 0, tw, th, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            } else {
                SetWindowPos(st.hwnd, null_mut(), 0, 0, tw, th, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let (rw, rh) = compute_render_size(tw, th);
            st.render_w = rw;
            st.render_h = rh;
            st.world.resize(rw, rh);
            st.renderer.resize(st.hwnd, rw, rh, st.settings.theme);
            if let Some(ref mut dxgi) = st.dxgi {
                dxgi.resize(rw, rh);
            }
        }
    }
}

fn step_and_render() {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(st) = borrow.as_mut() else { return };

        let now = qpc_now();
        let dt = ((now - st.last_qpc) as f64 / st.qpc_freq) as f32;
        st.last_qpc = now;

        if st.user_paused || st.auto_paused {
            return;
        }

        // Read cursor position: drag magnetic cleaning pad OR left-click-to-feed on desktop!
        let mouse = if st.settings.mouse_interact {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) } != 0 {
                unsafe { ScreenToClient(st.hwnd, &mut pt); }
                let sx = (st.render_w as f32) / (st.last_w.max(1) as f32);
                let sy = (st.render_h as f32) / (st.last_h.max(1) as f32);
                let m = (pt.x as f32 * sx, pt.y as f32 * sy);
                let ldown = (unsafe { GetAsyncKeyState(VK_LBUTTON) } as u16 & 0x8000) != 0;
                let on_desk = match st.display_mode {
                    DisplayMode::Wallpaper => is_desktop_foreground(st.hwnd),
                    DisplayMode::Windowed | DisplayMode::Fullscreen => unsafe { GetForegroundWindow() == st.hwnd },
                };

                if st.world.mag_pad.dragging {
                    let still_dragging = PAD_DRAGGING.load(Ordering::SeqCst);
                    let hook_owned = PAD_HOOK_OWNED.load(Ordering::SeqCst);
                    if !still_dragging || !on_desk || (!hook_owned && !ldown) {
                        st.world.mag_pad.dragging = false;
                        PAD_DRAGGING.store(false, Ordering::SeqCst);
                        PAD_HOOK_OWNED.store(false, Ordering::SeqCst);
                        st.world.save_state();
                    } else {
                        let nx = (m.0 + st.world.mag_pad.grab_ox).clamp(32.0, st.world.width - 32.0);
                        let ny = (m.1 + st.world.mag_pad.grab_oy).clamp(48.0, st.world.height - 50.0);
                        st.world.mag_pad.x = nx;
                        st.world.mag_pad.y = ny;
                        st.world.scrub_algae_at(nx, ny);
                    }
                } else if ldown && !st.prev_lbutton && on_desk {
                    if st.world.is_point_on_pad(m.0, m.1) {
                        st.world.mag_pad.dragging = true;
                        PAD_DRAGGING.store(true, Ordering::SeqCst);
                        PAD_HOOK_OWNED.store(false, Ordering::SeqCst);
                        st.world.mag_pad.grab_ox = st.world.mag_pad.x - m.0;
                        st.world.mag_pad.grab_oy = st.world.mag_pad.y - m.1;
                        st.world.scrub_algae_at(st.world.mag_pad.x, st.world.mag_pad.y);
                    } else if m.0 >= 0.0 && m.1 >= 0.0 && m.0 <= st.world.width && m.1 <= st.world.height {
                        st.world.drop_food(m.0, m.1);
                    }
                }

                st.prev_lbutton = ldown;
                Some(m)
            } else {
                st.prev_lbutton = false;
                st.world.mag_pad.dragging = false;
                None
            }
        } else {
            st.prev_lbutton = false;
            st.world.mag_pad.dragging = false;
            None
        };

        st.world.step(dt, mouse, st.settings.mouse_interact);

        if let Some(ref dxgi) = st.dxgi {
            st.renderer.draw_frame(&st.world);
            let (px, w, h) = st.renderer.buf_pixels();
            let hr = dxgi.present_bgra(px, w, h);
            if !st.logged_first_frame {
                st.logged_first_frame = true;
                append_diag(&format!("first_frame_dxgi hr=0x{:08X}\n", hr as u32));
            }
            return;
        }

        let hwnd = st.hwnd;
        drop(borrow);

        unsafe {
            InvalidateRect(hwnd, null(), 0);
            UpdateWindow(hwnd);
        }
    });
}

unsafe extern "system" fn wall_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            if wparam == TIMER_FRAME {
                step_and_render();
            } else if wparam == TIMER_AUTOPAUSE {
                sync_display_bounds_outer();
                APP.with(|cell| {
                    let Ok(mut borrow) = cell.try_borrow_mut() else { return };
                    let Some(st) = borrow.as_mut() else { return };
                    if st.preview_mode || !st.settings.auto_pause {
                        st.auto_paused = false;
                    } else {
                        let covered = is_desktop_covered(st.hwnd);
                        if st.auto_paused && !covered {
                            st.last_qpc = qpc_now();
                        }
                        st.auto_paused = covered;
                    }
                });
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            APP.with(|cell| {
                if let Ok(b) = cell.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        st.renderer.render(hdc, &st.world);
                    }
                }
            });
            EndPaint(hwnd, &ps);
            0
        }
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as i32;
            let h = ((lparam >> 16) & 0xFFFF) as i32;
            if w > 0 && h > 0 {
                APP.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.last_w = w;
                            st.last_h = h;
                            let (rw, rh) = compute_render_size(w, h);
                            st.render_w = rw;
                            st.render_h = rh;
                            st.world.resize(rw, rh);
                            st.renderer.resize(st.hwnd, rw, rh, st.settings.theme);
                            if let Some(ref mut dxgi) = st.dxgi {
                                dxgi.resize(rw, rh);
                            }
                        }
                    }
                });
            }
            0
        }
        WM_DISPLAYCHANGE => {
            sync_display_bounds_outer();
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE {
                let should_return = APP.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| b.as_ref().map(|st| st.display_mode != DisplayMode::Wallpaper && !st.started_preview))
                        .unwrap_or(false)
                });
                if should_return {
                    switch_display_mode_outer(DisplayMode::Wallpaper);
                }
            }
            0
        }
        WM_CLOSE => {
            let should_return = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|st| st.display_mode != DisplayMode::Wallpaper && !st.started_preview))
                    .unwrap_or(false)
            });
            if should_return {
                switch_display_mode_outer(DisplayMode::Wallpaper);
            } else {
                KillTimer(hwnd, TIMER_FRAME);
                KillTimer(hwnd, TIMER_AUTOPAUSE);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn tray_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_DISPLAYCHANGE => {
            // Top-level tray host reliably receives WM_DISPLAYCHANGE immediately on monitor plug/unplug!
            sync_display_bounds_outer();
            0
        }
        WM_TRAYICON => {
            let event = (lparam & 0xFFFF) as u32;
            if event == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            } else if event == WM_LBUTTONDBLCLK {
                handle_command(CMD_PAUSE);
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            handle_command(cmd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn add_tray_icon(tray_hwnd: HWND, icon: HICON) {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = tray_hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = icon;
    let tip = "Fishez Live Wallpaper (Right-click for options)";
    for (i, ch) in tip.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = ch;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid); }
}

fn remove_tray_icon(tray_hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = tray_hwnd;
    nid.uID = TRAY_UID;
    unsafe { Shell_NotifyIconW(NIM_DELETE, &mut nid); }
}

fn show_tray_menu(tray_hwnd: HWND) {
    let (paused, mode, theme, fish_count, fps, mouse, auto_pause, summary) = APP.with(|cell| {
        let b = cell.borrow();
        let st = b.as_ref().unwrap();
        (
            st.user_paused,
            st.display_mode,
            st.settings.theme,
            st.settings.fish_count,
            st.settings.target_fps,
            st.settings.mouse_interact,
            st.settings.auto_pause,
            st.world.tank_summary(),
        )
    });
    let autostart = is_autostart_enabled();
    let (total, babies, sick, clean_pct) = summary;
    let status_line = if sick > 0 {
        format!("Tank: {} fish ({} babies, {} sick) | Glass {}%", total, babies, sick, clean_pct)
    } else {
        format!("Tank: {} fish ({} babies) | Glass {}% clean", total, babies, clean_pct)
    };

    unsafe {
        let menu = CreatePopupMenu();
        let mode_menu = CreatePopupMenu();
        let theme_menu = CreatePopupMenu();
        let fish_menu = CreatePopupMenu();
        let fps_menu = CreatePopupMenu();

        let chk = |b: bool| if b { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };

        AppendMenuW(menu, MF_STRING, 0, wide(&status_line).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_PAUSE, wide(if paused { "Resume Fishez" } else { "Pause Fishez" }).as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_FEED, wide("Drop Fish Food").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_RESTOCK, wide("Restock Tank (Heal / Revive)").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        AppendMenuW(mode_menu, chk(mode == DisplayMode::Wallpaper), CMD_MODE_WALLPAPER, wide("Desktop Live Wallpaper").as_ptr());
        AppendMenuW(mode_menu, chk(mode == DisplayMode::Windowed), CMD_MODE_WINDOWED, wide("Windowed Aquarium").as_ptr());
        AppendMenuW(mode_menu, chk(mode == DisplayMode::Fullscreen), CMD_MODE_FULLSCREEN, wide("Fullscreen Aquarium (Esc to exit)").as_ptr());
        AppendMenuW(menu, MF_POPUP, mode_menu as usize, wide("Display Mode").as_ptr());

        AppendMenuW(theme_menu, chk(theme == Theme::PlantedFreshwater), CMD_THEME_KOI, wide("Planted Freshwater").as_ptr());
        AppendMenuW(theme_menu, chk(theme == Theme::CoralReef), CMD_THEME_REEF, wide("Coral Reef").as_ptr());
        AppendMenuW(theme_menu, chk(theme == Theme::MidnightTank), CMD_THEME_LAGOON, wide("Midnight Aquarium").as_ptr());
        AppendMenuW(theme_menu, chk(theme == Theme::MinimalOled), CMD_THEME_INK, wide("Minimal Dark (OLED)").as_ptr());
        AppendMenuW(menu, MF_POPUP, theme_menu as usize, wide("Aquarium Theme").as_ptr());

        AppendMenuW(fish_menu, chk(fish_count == 10), CMD_FISH_10, wide("Calm (10 fishez)").as_ptr());
        AppendMenuW(fish_menu, chk(fish_count == 20), CMD_FISH_20, wide("Normal (20 fishez)").as_ptr());
        AppendMenuW(fish_menu, chk(fish_count == 30), CMD_FISH_30, wide("Abundant (30 fishez)").as_ptr());
        AppendMenuW(fish_menu, chk(fish_count == 40), CMD_FISH_40, wide("Reef Party (40 fishez)").as_ptr());
        AppendMenuW(menu, MF_POPUP, fish_menu as usize, wide("Fish Count").as_ptr());

        AppendMenuW(fps_menu, chk(fps == 15), CMD_FPS_15, wide("Battery Saver (15 FPS)").as_ptr());
        AppendMenuW(fps_menu, chk(fps == 24), CMD_FPS_24, wide("Balanced Eco (24 FPS)").as_ptr());
        AppendMenuW(fps_menu, chk(fps == 30), CMD_FPS_30, wide("Smooth (30 FPS)").as_ptr());
        AppendMenuW(fps_menu, chk(fps == 60), CMD_FPS_60, wide("Fluid (60 FPS)").as_ptr());
        AppendMenuW(menu, MF_POPUP, fps_menu as usize, wide("Battery / FPS").as_ptr());

        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, chk(mouse), CMD_MOUSE, wide("Mouse Ripple & Scatter").as_ptr());
        AppendMenuW(menu, chk(auto_pause), CMD_AUTOPAUSE, wide("Auto-Pause When Covered").as_ptr());
        AppendMenuW(menu, chk(autostart), CMD_AUTOSTART, wide("Start with Windows").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, wide("Exit").as_ptr());

        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(tray_hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, tray_hwnd, null());
        DestroyMenu(menu);
    }
}

fn handle_command(cmd: usize) {
    if cmd == CMD_AUTOSTART {
        set_autostart(!is_autostart_enabled());
        return;
    }

    if cmd == CMD_MODE_WALLPAPER {
        switch_display_mode_outer(DisplayMode::Wallpaper);
        return;
    }
    if cmd == CMD_MODE_WINDOWED {
        switch_display_mode_outer(DisplayMode::Windowed);
        return;
    }
    if cmd == CMD_MODE_FULLSCREEN {
        switch_display_mode_outer(DisplayMode::Fullscreen);
        return;
    }

    let mut need_exit = false;
    let mut exit_hwnd: HWND = null_mut();

    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(st) = borrow.as_mut() else { return };

        match cmd {
            CMD_PAUSE => {
                st.user_paused = !st.user_paused;
                if !st.user_paused {
                    st.last_qpc = qpc_now();
                }
            }
            CMD_FEED => {
                let cx = st.world.width * 0.5;
                let cy = st.world.height * 0.22;
                st.world.food_cd = 0.0;
                st.world.drop_food(cx, cy);
            }
            CMD_RESTOCK => {
                st.world.restock_tank(st.settings.fish_count);
            }
            CMD_THEME_KOI | CMD_THEME_REEF | CMD_THEME_LAGOON | CMD_THEME_INK => {
                let t = Theme::from_u32((cmd - CMD_THEME_KOI) as u32);
                st.settings.theme = t;
                st.renderer.set_theme(st.hwnd, t);
                st.settings.save();
            }
            CMD_FISH_10 | CMD_FISH_20 | CMD_FISH_30 | CMD_FISH_40 => {
                let n = cmd - 2200;
                st.settings.fish_count = n;
                st.world.set_fish_count(n);
                st.settings.save();
            }
            CMD_FPS_15 | CMD_FPS_24 | CMD_FPS_30 | CMD_FPS_60 => {
                let fps = (cmd - 2300) as u32;
                st.settings.target_fps = fps;
                let ms = (1000 / fps.max(10)).max(15);
                unsafe {
                    KillTimer(st.hwnd, TIMER_FRAME);
                    SetTimer(st.hwnd, TIMER_FRAME, ms, null_mut());
                }
                st.settings.save();
            }
            CMD_MOUSE => {
                st.settings.mouse_interact = !st.settings.mouse_interact;
                st.settings.save();
            }
            CMD_AUTOPAUSE => {
                st.settings.auto_pause = !st.settings.auto_pause;
                if !st.settings.auto_pause {
                    st.auto_paused = false;
                }
                st.settings.save();
            }
            CMD_EXIT => {
                need_exit = true;
                exit_hwnd = st.hwnd;
            }
            _ => {}
        }
    });

    if need_exit && !exit_hwnd.is_null() {
        unsafe {
            KillTimer(exit_hwnd, TIMER_FRAME);
            KillTimer(exit_hwnd, TIMER_AUTOPAUSE);
            DestroyWindow(exit_hwnd);
        }
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VAL: &str = "FishezLiveWallpaper";

fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut sz = 0u32;
        let exists = RegQueryValueExW(hkey, wide(RUN_VAL).as_ptr(), null_mut(), null_mut(), null_mut(), &mut sz) == 0;
        RegCloseKey(hkey);
        exists
    }
}

fn set_autostart(enable: bool) {
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_WRITE, &mut hkey) != 0 {
            return;
        }
        let val = wide(RUN_VAL);
        if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.display());
                let wcmd = wide(&cmd);
                let byte_len = (wcmd.len() * 2) as u32;
                RegSetValueExW(hkey, val.as_ptr(), 0, REG_SZ, wcmd.as_ptr() as *const u8, byte_len);
            }
        } else {
            RegDeleteValueW(hkey, val.as_ptr());
        }
        RegCloseKey(hkey);
    }
}
