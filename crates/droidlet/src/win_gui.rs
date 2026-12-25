//! Ultra-light native Windows UI styled using Apple Human Interface Guidelines
//! tokens from `dickwu/apple-design-skill` (adapted cleanly to native Win32).
//!
//! Zero Electron, zero CEF, zero Qt, zero external crates — double-buffered GDI
//! with system Dark/Light mode, DWM immersive title bar, DPI-aware ClearType
//! typography, inset grouped cards, paired icon+text status pills, and real
//! actions backed directly by `droidlet-core`.

#[cfg(windows)]
pub fn open_status_window() -> Result<(), String> {
    use droidlet_core::adb::{self, AdbDevice};
    use droidlet_core::config::Preset;
    use droidlet_core::doctor::{run_doctor, HostReport};
    use droidlet_core::format_bytes;
    use droidlet_core::hypervisor;
    use droidlet_core::vmm;
    use droidlet_core::input::KeymapProfile;
    use droidlet_core::instance::{
        clone_instance, create_instance, list_instances, next_available_adb_port, remove_instance,
        Instance,
    };
    use std::ffi::{c_void, CString};
    use std::mem;
    use std::ptr;

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hdc = *mut c_void;
    type Hbitmap = *mut c_void;
    type Hbrush = *mut c_void;
    type Hpen = *mut c_void;
    type Hfont = *mut c_void;
    type Hgdiobj = *mut c_void;
    type Hicon = *mut c_void;
    type Hcursor = *mut c_void;
    type Hmenu = *mut c_void;
    type Hmodule = *mut c_void;
    type Farproc = *mut c_void;
    type Lresult = isize;
    type Wparam = usize;
    type Lparam = isize;

    const CS_HREDRAW: u32 = 0x0002;
    const CS_VREDRAW: u32 = 0x0001;
    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const CW_USEDEFAULT: i32 = i32::MIN;

    const WM_DESTROY: u32 = 0x0002;
    const WM_SIZE: u32 = 0x0005;
    const WM_PAINT: u32 = 0x000F;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const WM_GETMINMAXINFO: u32 = 0x0024;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_DPICHANGED: u32 = 0x02E0;

    const DT_LEFT: u32 = 0x0000;
    const DT_CENTER: u32 = 0x0001;
    const DT_RIGHT: u32 = 0x0002;
    const DT_VCENTER: u32 = 0x0004;
    const DT_SINGLELINE: u32 = 0x0020;
    const DT_END_ELLIPSIS: u32 = 0x8000;
    const DT_WORDBREAK: u32 = 0x0010;
    const DT_NOPREFIX: u32 = 0x0800;

    const TRANSPARENT: i32 = 1;
    const PS_SOLID: i32 = 0;
    const PS_NULL: i32 = 5;
    const SRCCOPY: u32 = 0x00CC_0020;
    const CLEARTYPE_QUALITY: u32 = 5;
    const IDC_ARROW: usize = 32512;
    const IDC_HAND: usize = 32649;
    const TOAST_TIMER_ID: usize = 1;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    const VK_1: usize = 0x31;
    const VK_2: usize = 0x32;
    const VK_3: usize = 0x33;
    const VK_4: usize = 0x34;
    const VK_F5: usize = 0x74;
    const VK_R: usize = 0x52;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    impl Rect {
        fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
            Self {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            }
        }
        fn width(&self) -> i32 {
            self.right - self.left
        }
        fn height(&self) -> i32 {
            self.bottom - self.top
        }
        fn contains(&self, x: i32, y: i32) -> bool {
            x >= self.left && x < self.right && y >= self.top && y < self.bottom
        }
    }

    #[repr(C)]
    struct PaintStruct {
        hdc: Hdc,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct MinMaxInfo {
        pt_reserved: Point,
        pt_max_size: Point,
        pt_max_position: Point,
        pt_min_track_size: Point,
        pt_max_track_size: Point,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: Hicon,
        h_cursor: Hcursor,
        hbr_background: Hbrush,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> Hmodule;
        fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const u8) -> Farproc;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: Hwnd,
            h_menu: Hmenu,
            h_instance: Hinstance,
            lp_param: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
        fn PostQuitMessage(n_exit_code: i32);
        fn BeginPaint(hwnd: Hwnd, lp_paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, lp_paint: *const PaintStruct) -> i32;
        fn GetClientRect(hwnd: Hwnd, lp_rect: *mut Rect) -> i32;
        fn InvalidateRect(hwnd: Hwnd, lp_rect: *const Rect, b_erase: i32) -> i32;
        fn DrawTextW(
            hdc: Hdc,
            lpch_text: *const u16,
            cch_text: i32,
            lprc: *mut Rect,
            format: u32,
        ) -> i32;
        fn FillRect(hdc: Hdc, lprc: *const Rect, hbr: Hbrush) -> i32;
        fn LoadCursorW(h_instance: Hinstance, lp_cursor_name: *const u16) -> Hcursor;
        fn SetCursor(h_cursor: Hcursor) -> Hcursor;
        fn SetTimer(hwnd: Hwnd, id: usize, elapse: u32, func: *const c_void) -> usize;
        fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
        fn SetWindowPos(
            hwnd: Hwnd,
            after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn CreateCompatibleBitmap(hdc: Hdc, cx: i32, cy: i32) -> Hbitmap;
        fn BitBlt(
            hdc: Hdc,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: Hdc,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> i32;
        fn DeleteDC(hdc: Hdc) -> i32;
        fn DeleteObject(ho: Hgdiobj) -> i32;
        fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn CreatePen(i_style: i32, c_width: i32, color: u32) -> Hpen;
        fn RoundRect(
            hdc: Hdc,
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            width: i32,
            height: i32,
        ) -> i32;
        fn Ellipse(hdc: Hdc, left: i32, top: i32, right: i32, bottom: i32) -> i32;
        fn MoveToEx(hdc: Hdc, x: i32, y: i32, lppt: *mut Point) -> i32;
        fn LineTo(hdc: Hdc, x: i32, y: i32) -> i32;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> Hfont;
    }

    /// Converts RGB hex channels to Win32 GDI COLORREF (0x00BBGGRR).
    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    /// Exact tokens from `dickwu/apple-design-skill` `references/tokens.md`.
    #[derive(Clone, Copy)]
    struct Palette {
        dark: bool,
        bg_grouped: u32,
        bg_sidebar: u32,
        bg_cell: u32,
        bg_nav_active: u32,
        bg_hover: u32,
        fill_2: u32,
        label: u32,
        label_2: u32,
        separator: u32,
        accent_fill: u32,
        accent_fill_hover: u32,
        accent_text: u32,
        red_fill: u32,
        red_fill_hover: u32,
        green: u32,
        green_text: u32,
        orange: u32,
        orange_text: u32,
        toast_bg: u32,
        toast_fg: u32,
        white: u32,
    }

    impl Palette {
        fn light() -> Self {
            Self {
                dark: false,
                bg_grouped: rgb(0xF2, 0xF2, 0xF7),
                bg_sidebar: rgb(0xF7, 0xF7, 0xFA),
                bg_cell: rgb(0xFF, 0xFF, 0xFF),
                bg_nav_active: rgb(0xE4, 0xEC, 0xFA),
                bg_hover: rgb(0xEC, 0xEC, 0xF2),
                fill_2: rgb(0xE8, 0xE8, 0xED),
                label: rgb(0x00, 0x00, 0x00),
                label_2: rgb(0x5E, 0x5E, 0x63),
                separator: rgb(0xD1, 0xD1, 0xD6),
                accent_fill: rgb(0x00, 0x71, 0xEC),
                accent_fill_hover: rgb(0x00, 0x62, 0xCE),
                accent_text: rgb(0x00, 0x62, 0xCE),
                red_fill: rgb(0xDE, 0x33, 0x2A),
                red_fill_hover: rgb(0xC2, 0x29, 0x21),
                green: rgb(0x34, 0xC7, 0x59),
                green_text: rgb(0x00, 0x73, 0x29),
                orange: rgb(0xFF, 0x95, 0x00),
                orange_text: rgb(0x9E, 0x4E, 0x00),
                toast_bg: rgb(0x1C, 0x1C, 0x1E),
                toast_fg: rgb(0xFF, 0xFF, 0xFF),
                white: rgb(0xFF, 0xFF, 0xFF),
            }
        }

        fn dark() -> Self {
            Self {
                dark: true,
                bg_grouped: rgb(0x00, 0x00, 0x00),
                bg_sidebar: rgb(0x11, 0x11, 0x13),
                bg_cell: rgb(0x1C, 0x1C, 0x1E),
                bg_nav_active: rgb(0x1E, 0x2A, 0x3A),
                bg_hover: rgb(0x26, 0x26, 0x29),
                fill_2: rgb(0x33, 0x33, 0x38),
                label: rgb(0xFF, 0xFF, 0xFF),
                label_2: rgb(0xA4, 0xA4, 0xAE),
                separator: rgb(0x38, 0x38, 0x3A),
                accent_fill: rgb(0x09, 0x74, 0xDF),
                accent_fill_hover: rgb(0x1A, 0x85, 0xF0),
                accent_text: rgb(0x3F, 0x9E, 0xFF),
                red_fill: rgb(0xD8, 0x3B, 0x31),
                red_fill_hover: rgb(0xE8, 0x4C, 0x42),
                green: rgb(0x30, 0xD1, 0x58),
                green_text: rgb(0x4A, 0xDF, 0x6D),
                orange: rgb(0xFF, 0x9F, 0x0A),
                orange_text: rgb(0xFF, 0xB3, 0x40),
                toast_bg: rgb(0x2C, 0x2C, 0x2E),
                toast_fg: rgb(0xFF, 0xFF, 0xFF),
                white: rgb(0xFF, 0xFF, 0xFF),
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Tab {
        Overview,
        Instances,
        Devices,
        Keymaps,
    }

    #[derive(Clone)]
    enum HitAction {
        SwitchTab(Tab),
        RunDiagnostics,
        CreateInstance,
        CloneInstance(String),
        RemoveInstance(String),
        RefreshDevices,
        SaveKeymapDev,
        SaveKeymapWasd,
    }

    #[derive(Clone)]
    struct HitRegion {
        rect: Rect,
        action: HitAction,
    }

    struct Fonts {
        large_title: Hfont,
        title_2: Hfont,
        headline: Hfont,
        body: Hfont,
        subhead: Hfont,
        footnote: Hfont,
        caption: Hfont,
    }

    impl Fonts {
        fn new(dpi: i32) -> Self {
            fn make(pt: i32, weight: i32, dpi: i32) -> Hfont {
                let face = to_wide("Segoe UI");
                let px = -((pt * dpi + 36) / 72);
                unsafe {
                    CreateFontW(
                        px,
                        0,
                        0,
                        0,
                        weight,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        CLEARTYPE_QUALITY,
                        0,
                        face.as_ptr(),
                    )
                }
            }
            Self {
                large_title: make(21, 700, dpi),
                title_2: make(14, 600, dpi),
                headline: make(12, 600, dpi),
                body: make(11, 400, dpi),
                subhead: make(10, 600, dpi),
                footnote: make(10, 400, dpi),
                caption: make(9, 600, dpi),
            }
        }
    }

    impl Drop for Fonts {
        fn drop(&mut self) {
            unsafe {
                for f in [
                    self.large_title,
                    self.title_2,
                    self.headline,
                    self.body,
                    self.subhead,
                    self.footnote,
                    self.caption,
                ] {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
            }
        }
    }

    struct AppState {
        tab: Tab,
        dpi: i32,
        palette: Palette,
        report: HostReport,
        vm_probe_text: Option<(bool, String)>,
        instances: Vec<Instance>,
        devices: Vec<AdbDevice>,
        devices_error: Option<String>,
        hits: Vec<HitRegion>,
        hover_idx: Option<usize>,
        pressed_idx: Option<usize>,
        toast: Option<String>,
    }

    impl AppState {
        fn new(dpi: i32) -> Self {
            let mut s = Self {
                tab: Tab::Overview,
                dpi,
                palette: detect_system_palette(),
                report: run_doctor(),
                vm_probe_text: None,
                instances: list_instances().unwrap_or_default(),
                devices: Vec::new(),
                devices_error: None,
                hits: Vec::new(),
                hover_idx: None,
                pressed_idx: None,
                toast: None,
            };
            s.refresh_devices();
            s
        }

        fn refresh_all(&mut self) {
            self.palette = detect_system_palette();
            self.report = run_doctor();
            self.instances = list_instances().unwrap_or_default();
            self.refresh_devices();
        }

        fn refresh_devices(&mut self) {
            let sdk = adb::discover_sdk();
            match adb::list_devices(&sdk) {
                Ok(list) => {
                    self.devices = list;
                    self.devices_error = None;
                }
                Err(e) => {
                    self.devices.clear();
                    self.devices_error = Some(e.to_string());
                }
            }
        }

        fn show_toast(&mut self, hwnd: Hwnd, msg: String) {
            self.toast = Some(msg);
            unsafe {
                SetTimer(hwnd, TOAST_TIMER_ID, 3200, ptr::null());
            }
        }

        fn px(&self, logical: i32) -> i32 {
            (logical * self.dpi + 48) / 96
        }
    }

    static mut STATE: *mut AppState = ptr::null_mut();

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn detect_system_palette() -> Palette {
        let Ok(dll) = CString::new("advapi32.dll") else {
            return Palette::light();
        };
        let Ok(sym) = CString::new("RegGetValueW") else {
            return Palette::light();
        };
        unsafe {
            let h = LoadLibraryA(dll.as_ptr() as *const u8);
            if h.is_null() {
                return Palette::light();
            }
            let p = GetProcAddress(h, sym.as_ptr() as *const u8);
            if p.is_null() {
                return Palette::light();
            }
            type FnRegGetValueW = unsafe extern "system" fn(
                usize,
                *const u16,
                *const u16,
                u32,
                *mut u32,
                *mut c_void,
                *mut u32,
            ) -> i32;
            let reg_get: FnRegGetValueW = mem::transmute(p);
            const HKEY_CURRENT_USER: usize = 0x8000_0001;
            const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
            let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let value = to_wide("AppsUseLightTheme");
            let mut data: u32 = 1;
            let mut size: u32 = mem::size_of::<u32>() as u32;
            let rc = reg_get(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            );
            if rc == 0 && data == 0 {
                Palette::dark()
            } else {
                Palette::light()
            }
        }
    }

    fn apply_dwm_chrome(hwnd: Hwnd, dark: bool) {
        let Ok(dll) = CString::new("dwmapi.dll") else {
            return;
        };
        let Ok(sym) = CString::new("DwmSetWindowAttribute") else {
            return;
        };
        unsafe {
            let h = LoadLibraryA(dll.as_ptr() as *const u8);
            if h.is_null() {
                return;
            }
            let p = GetProcAddress(h, sym.as_ptr() as *const u8);
            if p.is_null() {
                return;
            }
            type FnDwmSetAttr =
                unsafe extern "system" fn(Hwnd, u32, *const c_void, u32) -> i32;
            let set_attr: FnDwmSetAttr = mem::transmute(p);
            let dark_val: i32 = if dark { 1 } else { 0 };
            let _ = set_attr(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast(),
                mem::size_of::<i32>() as u32,
            );
            let corner: u32 = DWMWCP_ROUND;
            let _ = set_attr(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const u32).cast(),
                mem::size_of::<u32>() as u32,
            );
        }
    }

    fn enable_per_monitor_dpi() {
        let Ok(dll) = CString::new("user32.dll") else {
            return;
        };
        let Ok(sym) = CString::new("SetProcessDpiAwarenessContext") else {
            return;
        };
        unsafe {
            let h = LoadLibraryA(dll.as_ptr() as *const u8);
            if h.is_null() {
                return;
            }
            let p = GetProcAddress(h, sym.as_ptr() as *const u8);
            if p.is_null() {
                return;
            }
            type FnSetDpi = unsafe extern "system" fn(isize) -> i32;
            let set_dpi: FnSetDpi = mem::transmute(p);
            let _ = set_dpi(-4);
        }
    }

    fn query_window_dpi(hwnd: Hwnd) -> i32 {
        let Ok(dll) = CString::new("user32.dll") else {
            return 96;
        };
        let Ok(sym) = CString::new("GetDpiForWindow") else {
            return 96;
        };
        unsafe {
            let h = LoadLibraryA(dll.as_ptr() as *const u8);
            if h.is_null() {
                return 96;
            }
            let p = GetProcAddress(h, sym.as_ptr() as *const u8);
            if p.is_null() {
                return 96;
            }
            type FnGetDpi = unsafe extern "system" fn(Hwnd) -> u32;
            let get_dpi: FnGetDpi = mem::transmute(p);
            let d = get_dpi(hwnd);
            if d == 0 {
                96
            } else {
                d as i32
            }
        }
    }

    unsafe fn fill_rect(hdc: Hdc, r: Rect, color: u32) {
        let br = CreateSolidBrush(color);
        FillRect(hdc, &r, br);
        DeleteObject(br);
    }

    unsafe fn round_rect_fill(
        hdc: Hdc,
        r: Rect,
        radius: i32,
        fill_color: u32,
        border_color: Option<u32>,
    ) {
        let br = CreateSolidBrush(fill_color);
        let pen = match border_color {
            Some(c) => CreatePen(PS_SOLID, 1, c),
            None => CreatePen(PS_NULL, 0, 0),
        };
        let old_br = SelectObject(hdc, br);
        let old_pen = SelectObject(hdc, pen);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        DeleteObject(br);
        DeleteObject(pen);
    }

    unsafe fn hline(hdc: Hdc, x1: i32, x2: i32, y: i32, color: u32) {
        let pen = CreatePen(PS_SOLID, 1, color);
        let old = SelectObject(hdc, pen);
        let mut pt = Point { x: 0, y: 0 };
        MoveToEx(hdc, x1, y, &mut pt);
        LineTo(hdc, x2, y);
        SelectObject(hdc, old);
        DeleteObject(pen);
    }

    unsafe fn vline(hdc: Hdc, x: i32, y1: i32, y2: i32, color: u32) {
        let pen = CreatePen(PS_SOLID, 1, color);
        let old = SelectObject(hdc, pen);
        let mut pt = Point { x: 0, y: 0 };
        MoveToEx(hdc, x, y1, &mut pt);
        LineTo(hdc, x, y2);
        SelectObject(hdc, old);
        DeleteObject(pen);
    }

    unsafe fn draw_text(hdc: Hdc, s: &str, mut r: Rect, font: Hfont, color: u32, flags: u32) {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let wide = to_wide(s);
        DrawTextW(
            hdc,
            wide.as_ptr(),
            (wide.len() - 1) as i32,
            &mut r,
            flags | DT_NOPREFIX,
        );
        SelectObject(hdc, old);
    }

    unsafe fn draw_dot(hdc: Hdc, cx: i32, cy: i32, d: i32, color: u32) {
        let br = CreateSolidBrush(color);
        let pen = CreatePen(PS_NULL, 0, 0);
        let old_br = SelectObject(hdc, br);
        let old_pen = SelectObject(hdc, pen);
        Ellipse(hdc, cx, cy, cx + d, cy + d);
        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        DeleteObject(br);
        DeleteObject(pen);
    }

    unsafe fn draw_pill_badge(
        hdc: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dot_color: u32,
        text_color: u32,
        bg_color: u32,
        text: &str,
        font: Hfont,
        s: &AppState,
    ) {
        round_rect_fill(hdc, Rect::new(x, y, w, h), h, bg_color, None);
        let d = s.px(7);
        draw_dot(hdc, x + s.px(10), y + (h - d) / 2, d, dot_color);
        draw_text(
            hdc,
            text,
            Rect::new(x + s.px(21), y, w - s.px(26), h),
            font,
            text_color,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe fn draw_button(
        hdc: Hdc,
        state: &mut AppState,
        r: Rect,
        label: &str,
        font: Hfont,
        fill: u32,
        fill_hover: u32,
        fg: u32,
        border: Option<u32>,
        action: HitAction,
    ) {
        let idx = state.hits.len();
        let hovered = state.hover_idx == Some(idx);
        let bg = if hovered { fill_hover } else { fill };
        round_rect_fill(hdc, r, state.px(14), bg, border);
        draw_text(
            hdc,
            label,
            r,
            font,
            fg,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        state.hits.push(HitRegion { rect: r, action });
    }

    unsafe fn draw_kv_row(
        hdc: Hdc,
        s: &AppState,
        fonts: &Fonts,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        key: &str,
        val: &str,
        val_color: u32,
        divider: bool,
    ) {
        let pad = s.px(16);
        let key_w = s.px(160);
        draw_text(
            hdc,
            key,
            Rect::new(x + pad, y, key_w, h),
            fonts.body,
            s.palette.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            val,
            Rect::new(x + pad + key_w, y, w - pad * 2 - key_w, h),
            fonts.body,
            val_color,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        if divider {
            hline(hdc, x + pad, x + w - pad, y + h, s.palette.separator);
        }
    }

    unsafe fn render(hdc: Hdc, w: i32, h: i32, state: &mut AppState) {
        let p = state.palette;
        let fonts = Fonts::new(state.dpi);
        state.hits.clear();

        fill_rect(hdc, Rect::new(0, 0, w, h), p.bg_grouped);

        let sidebar_w = state.px(210);
        fill_rect(hdc, Rect::new(0, 0, sidebar_w, h), p.bg_sidebar);
        vline(hdc, sidebar_w, 0, h, p.separator);

        let pad = state.px(16);
        let badge_sz = state.px(30);
        round_rect_fill(
            hdc,
            Rect::new(pad, state.px(20), badge_sz, badge_sz),
            state.px(14),
            p.accent_fill,
            None,
        );
        draw_text(
            hdc,
            "d",
            Rect::new(pad, state.px(19), badge_sz, badge_sz),
            fonts.title_2,
            p.white,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            "droidlet",
            Rect::new(pad + badge_sz + state.px(10), state.px(19), state.px(120), state.px(20)),
            fonts.headline,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            concat!("v", env!("CARGO_PKG_VERSION"), "  •  Pure Rust"),
            Rect::new(pad + badge_sz + state.px(10), state.px(36), state.px(130), state.px(16)),
            fonts.footnote,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let nav_items = [
            (Tab::Overview, "Overview"),
            (Tab::Instances, "Instances"),
            (Tab::Devices, "Devices"),
            (Tab::Keymaps, "Keymaps"),
        ];
        let mut ny = state.px(74);
        let nav_h = state.px(36);
        for (tab, label) in nav_items {
            let r = Rect::new(state.px(10), ny, sidebar_w - state.px(20), nav_h);
            let idx = state.hits.len();
            let active = state.tab == tab;
            let hovered = state.hover_idx == Some(idx);
            if active {
                round_rect_fill(hdc, r, state.px(14), p.bg_nav_active, None);
            } else if hovered {
                round_rect_fill(hdc, r, state.px(14), p.bg_hover, None);
            }
            let text_color = if active { p.accent_text } else { p.label };
            draw_text(
                hdc,
                label,
                Rect::new(r.left + state.px(12), r.top, r.width() - state.px(44), r.height()),
                if active { fonts.headline } else { fonts.body },
                text_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let count_opt = match tab {
                Tab::Instances => Some(state.instances.len()),
                Tab::Devices => Some(state.devices.len()),
                _ => None,
            };
            if let Some(c) = count_opt {
                draw_text(
                    hdc,
                    &c.to_string(),
                    Rect::new(r.right - state.px(34), r.top, state.px(24), r.height()),
                    fonts.caption,
                    if active { p.accent_text } else { p.label_2 },
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            state.hits.push(HitRegion {
                rect: r,
                action: HitAction::SwitchTab(tab),
            });
            ny += nav_h + state.px(4);
        }

        let hv_ok = state.report.hypervisor.available;
        draw_pill_badge(
            hdc,
            state.px(14),
            h - state.px(66),
            sidebar_w - state.px(28),
            state.px(26),
            if hv_ok { p.green } else { p.orange },
            if hv_ok { p.green_text } else { p.orange_text },
            p.bg_cell,
            if hv_ok { "WHPX Ready" } else { "WHPX Inactive" },
            fonts.caption,
            state,
        );
        let ram_summary = match (state.report.avail_ram_mb, state.report.total_ram_mb) {
            (Some(a), Some(t)) => format!("{a} / {t} MiB RAM"),
            _ => "RAM unavailable".into(),
        };
        draw_text(
            hdc,
            &ram_summary,
            Rect::new(state.px(16), h - state.px(34), sidebar_w - state.px(32), state.px(18)),
            fonts.footnote,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let cx = sidebar_w + state.px(24);
        let cw = (w - cx - state.px(24)).max(state.px(240));
        let top_y = state.px(20);

        match state.tab {
            Tab::Overview => render_overview(hdc, state, &fonts, cx, top_y, cw),
            Tab::Instances => render_instances(hdc, state, &fonts, cx, top_y, cw),
            Tab::Devices => render_devices(hdc, state, &fonts, cx, top_y, cw),
            Tab::Keymaps => render_keymaps(hdc, state, &fonts, cx, top_y, cw),
        }

        if let Some(msg) = state.toast.clone() {
            let tw = (cw - state.px(80)).clamp(state.px(220), state.px(460));
            let th = state.px(36);
            let tx = cx + (cw - tw) / 2;
            let ty = h - th - state.px(18);
            round_rect_fill(hdc, Rect::new(tx, ty, tw, th), state.px(18), p.toast_bg, None);
            draw_text(
                hdc,
                &msg,
                Rect::new(tx + state.px(14), ty, tw - state.px(28), th),
                fonts.subhead,
                p.toast_fg,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    unsafe fn render_overview(
        hdc: Hdc,
        state: &mut AppState,
        fonts: &Fonts,
        cx: i32,
        top_y: i32,
        cw: i32,
    ) {
        let p = state.palette;
        draw_text(
            hdc,
            "Overview",
            Rect::new(cx, top_y, cw - state.px(160), state.px(34)),
            fonts.large_title,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_button(
            hdc,
            state,
            Rect::new(cx + cw - state.px(148), top_y + state.px(1), state.px(148), state.px(32)),
            "Run Diagnostics",
            fonts.subhead,
            p.accent_fill,
            p.accent_fill_hover,
            p.white,
            None,
            HitAction::RunDiagnostics,
        );

        let mut y = top_y + state.px(52);
        draw_text(
            hdc,
            "HOST & HYPERVISOR",
            Rect::new(cx + state.px(14), y, cw, state.px(18)),
            fonts.caption,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        y += state.px(22);

        let row_h = state.px(42);
        let card1_h = row_h * 5;
        round_rect_fill(hdc, Rect::new(cx, y, cw, card1_h), state.px(22), p.bg_cell, Some(p.separator));

        let host_line = format!(
            "{} / {}  ({} threads)",
            state.report.os, state.report.arch, state.report.cpu_threads
        );
        draw_kv_row(hdc, state, fonts, cx, y, cw, row_h, "Platform", &host_line, p.label_2, true);

        let mem_line = match (state.report.avail_ram_mb, state.report.total_ram_mb) {
            (Some(a), Some(t)) => format!("{a} MiB free / {t} MiB total"),
            _ => "Unavailable".into(),
        };
        draw_kv_row(hdc, state, fonts, cx, y + row_h, cw, row_h, "Memory", &mem_line, p.label_2, true);

        let disk_line = state
            .report
            .free_disk_mb
            .map(|d| format!("{d} MiB available"))
            .unwrap_or_else(|| "Unavailable".into());
        draw_kv_row(
            hdc,
            state,
            fonts,
            cx,
            y + row_h * 2,
            cw,
            row_h,
            "Free Storage",
            &disk_line,
            p.label_2,
            true,
        );

        let hv_ok = state.report.hypervisor.available;
        draw_kv_row(
            hdc,
            state,
            fonts,
            cx,
            y + row_h * 3,
            cw,
            row_h,
            "Hypervisor",
            if hv_ok { "WHPX Ready" } else { "WHPX Inactive" },
            if hv_ok { p.green_text } else { p.orange_text },
            true,
        );

        let preset_val = format!("{} preset", state.report.recommended_preset.as_str());
        draw_kv_row(
            hdc,
            state,
            fonts,
            cx,
            y + row_h * 4,
            cw,
            row_h,
            "Recommended",
            &preset_val,
            p.accent_text,
            false,
        );

        y += card1_h + state.px(22);

        draw_text(
            hdc,
            "ANDROID SDK & TOOLING",
            Rect::new(cx + state.px(14), y, cw, state.px(18)),
            fonts.caption,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        y += state.px(22);

        let card2_h = row_h * 3;
        round_rect_fill(hdc, Rect::new(cx, y, cw, card2_h), state.px(22), p.bg_cell, Some(p.separator));

        let adb_str = state
            .report
            .sdk
            .adb
            .as_ref()
            .map(|_| "Installed".to_string())
            .unwrap_or_else(|| "Not found".into());
        let adb_color = if state.report.sdk.adb.is_some() { p.green_text } else { p.orange_text };
        draw_kv_row(hdc, state, fonts, cx, y, cw, row_h, "ADB Bridge", &adb_str, adb_color, true);

        let runner_str = match (state.report.sdk.emulator.is_some(), state.report.sdk.qemu.is_some()) {
            (true, true) => "Emulator + QEMU",
            (true, false) => "Android SDK Emulator",
            (false, true) => "QEMU x86_64",
            (false, false) => "Planned in v0.2 (Native VMM)",
        };
        draw_kv_row(hdc, state, fonts, cx, y + row_h, cw, row_h, "Guest Runner", runner_str, p.label_2, true);

        let sdk_meta = format!(
            "{} platforms  •  {} system images",
            state.report.sdk.platforms.len(),
            state.report.sdk.system_images.len()
        );
        draw_kv_row(
            hdc,
            state,
            fonts,
            cx,
            y + row_h * 2,
            cw,
            row_h,
            "Installed Packages",
            &sdk_meta,
            p.label_2,
            false,
        );

        y += card2_h + state.px(18);

        let note_text = if let Some((ok, detail)) = &state.vm_probe_text {
            format!(
                "VM Probe {}: {detail}",
                if *ok { "Passed" } else { "Failed" }
            )
        } else {
            "Tip: Click 'Run Diagnostics' to test live WHPX partition creation, or open 'Instances' to create a sparse zero-bloat profile.".into()
        };
        let note_h = state.px(52);
        round_rect_fill(hdc, Rect::new(cx, y, cw, note_h), state.px(18), p.bg_cell, Some(p.separator));
        draw_text(
            hdc,
            &note_text,
            Rect::new(cx + state.px(16), y + state.px(8), cw - state.px(32), note_h - state.px(16)),
            fonts.footnote,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_WORDBREAK,
        );
    }

    unsafe fn render_instances(
        hdc: Hdc,
        state: &mut AppState,
        fonts: &Fonts,
        cx: i32,
        top_y: i32,
        cw: i32,
    ) {
        let p = state.palette;
        draw_text(
            hdc,
            "Instances",
            Rect::new(cx, top_y, cw - state.px(160), state.px(34)),
            fonts.large_title,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_button(
            hdc,
            state,
            Rect::new(cx + cw - state.px(148), top_y + state.px(1), state.px(148), state.px(32)),
            "Create Instance",
            fonts.subhead,
            p.accent_fill,
            p.accent_fill_hover,
            p.white,
            None,
            HitAction::CreateInstance,
        );

        let mut y = top_y + state.px(52);
        draw_text(
            hdc,
            "SPARSE PROFILES (ZERO PHYSICAL BYTES UNTIL WRITTEN)",
            Rect::new(cx + state.px(14), y, cw, state.px(18)),
            fonts.caption,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        y += state.px(22);

        if state.instances.is_empty() {
            let empty_h = state.px(136);
            round_rect_fill(hdc, Rect::new(cx, y, cw, empty_h), state.px(22), p.bg_cell, Some(p.separator));
            draw_text(
                hdc,
                "No instances yet",
                Rect::new(cx + state.px(20), y + state.px(34), cw - state.px(40), state.px(24)),
                fonts.headline,
                p.label,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text(
                hdc,
                "Click 'Create Instance' to spin up an ultra-light 512 MiB profile with a 1 GiB sparse disk.",
                Rect::new(cx + state.px(40), y + state.px(64), cw - state.px(80), state.px(36)),
                fonts.footnote,
                p.label_2,
                DT_CENTER | DT_WORDBREAK,
            );
            return;
        }

        let row_h = state.px(62);
        let max_rows = state.instances.len().min(6);
        let card_h = row_h * max_rows as i32;
        round_rect_fill(hdc, Rect::new(cx, y, cw, card_h), state.px(22), p.bg_cell, Some(p.separator));

        let items = state.instances.clone();
        for (i, inst) in items.iter().take(max_rows).enumerate() {
            let ry = y + (i as i32) * row_h;
            let pad = state.px(16);
            draw_text(
                hdc,
                &inst.config.name,
                Rect::new(cx + pad, ry + state.px(11), cw - state.px(140), state.px(20)),
                fonts.headline,
                p.label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let disk_str = inst
                .disk_info
                .as_ref()
                .map(|d| {
                    format!(
                        "{} used / {} virtual",
                        format_bytes(d.allocated_bytes),
                        format_bytes(d.virtual_bytes)
                    )
                })
                .unwrap_or_else(|| "no disk".into());
            let sub = format!(
                "{}  •  {} MiB RAM  •  {} vCPU  •  {}  •  port {}",
                inst.config.preset.as_str(),
                inst.config.ram_mb,
                inst.config.cpus,
                disk_str,
                inst.config.adb_port
            );
            draw_text(
                hdc,
                &sub,
                Rect::new(cx + pad, ry + state.px(32), cw - state.px(130), state.px(18)),
                fonts.footnote,
                p.label_2,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            draw_button(
                hdc,
                state,
                Rect::new(
                    cx + cw - state.px(172),
                    ry + (row_h - state.px(28)) / 2,
                    state.px(68),
                    state.px(28),
                ),
                "Clone",
                fonts.caption,
                p.fill_2,
                p.bg_hover,
                p.label,
                Some(p.separator),
                HitAction::CloneInstance(inst.config.name.clone()),
            );

            draw_button(
                hdc,
                state,
                Rect::new(
                    cx + cw - state.px(96),
                    ry + (row_h - state.px(28)) / 2,
                    state.px(80),
                    state.px(28),
                ),
                "Remove",
                fonts.caption,
                p.red_fill,
                p.red_fill_hover,
                p.white,
                None,
                HitAction::RemoveInstance(inst.config.name.clone()),
            );

            if i + 1 < max_rows {
                hline(hdc, cx + pad, cx + cw - pad, ry + row_h, p.separator);
            }
        }
    }

    unsafe fn render_devices(
        hdc: Hdc,
        state: &mut AppState,
        fonts: &Fonts,
        cx: i32,
        top_y: i32,
        cw: i32,
    ) {
        let p = state.palette;
        draw_text(
            hdc,
            "Devices",
            Rect::new(cx, top_y, cw - state.px(160), state.px(34)),
            fonts.large_title,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_button(
            hdc,
            state,
            Rect::new(cx + cw - state.px(148), top_y + state.px(1), state.px(148), state.px(32)),
            "Refresh Devices",
            fonts.subhead,
            p.accent_fill,
            p.accent_fill_hover,
            p.white,
            None,
            HitAction::RefreshDevices,
        );

        let mut y = top_y + state.px(52);
        draw_text(
            hdc,
            "ATTACHED ADB DEVICES",
            Rect::new(cx + state.px(14), y, cw, state.px(18)),
            fonts.caption,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        y += state.px(22);

        if let Some(err) = &state.devices_error {
            let h_card = state.px(92);
            round_rect_fill(hdc, Rect::new(cx, y, cw, h_card), state.px(22), p.bg_cell, Some(p.separator));
            draw_text(
                hdc,
                err,
                Rect::new(cx + state.px(18), y + state.px(18), cw - state.px(36), h_card - state.px(36)),
                fonts.body,
                p.orange_text,
                DT_LEFT | DT_VCENTER | DT_WORDBREAK,
            );
            return;
        }

        if state.devices.is_empty() {
            let empty_h = state.px(128);
            round_rect_fill(hdc, Rect::new(cx, y, cw, empty_h), state.px(22), p.bg_cell, Some(p.separator));
            draw_text(
                hdc,
                "No devices connected",
                Rect::new(cx + state.px(20), y + state.px(32), cw - state.px(40), state.px(22)),
                fonts.headline,
                p.label,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text(
                hdc,
                "Plug in an Android phone over USB or start an emulator, then click 'Refresh Devices'.",
                Rect::new(cx + state.px(40), y + state.px(60), cw - state.px(80), state.px(36)),
                fonts.footnote,
                p.label_2,
                DT_CENTER | DT_WORDBREAK,
            );
            return;
        }

        let row_h = state.px(56);
        let max_rows = state.devices.len().min(7);
        let card_h = row_h * max_rows as i32;
        round_rect_fill(hdc, Rect::new(cx, y, cw, card_h), state.px(22), p.bg_cell, Some(p.separator));
        for (i, d) in state.devices.iter().take(max_rows).enumerate() {
            let ry = y + (i as i32) * row_h;
            let pad = state.px(16);
            draw_text(
                hdc,
                &d.serial,
                Rect::new(cx + pad, ry + state.px(10), cw - state.px(140), state.px(20)),
                fonts.headline,
                p.label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text(
                hdc,
                if d.details.is_empty() { "adb transport" } else { &d.details },
                Rect::new(cx + pad, ry + state.px(29), cw - state.px(140), state.px(18)),
                fonts.footnote,
                p.label_2,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            let online = d.state == "device";
            draw_pill_badge(
                hdc,
                cx + cw - state.px(116),
                ry + (row_h - state.px(24)) / 2,
                state.px(100),
                state.px(24),
                if online { p.green } else { p.orange },
                if online { p.green_text } else { p.orange_text },
                p.fill_2,
                &d.state,
                fonts.caption,
                state,
            );
            if i + 1 < max_rows {
                hline(hdc, cx + pad, cx + cw - pad, ry + row_h, p.separator);
            }
        }
    }

    unsafe fn render_keymaps(
        hdc: Hdc,
        state: &mut AppState,
        fonts: &Fonts,
        cx: i32,
        top_y: i32,
        cw: i32,
    ) {
        let p = state.palette;
        draw_text(
            hdc,
            "Keymaps",
            Rect::new(cx, top_y, cw, state.px(34)),
            fonts.large_title,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let mut y = top_y + state.px(52);
        draw_text(
            hdc,
            "STARTER TOUCH-MAPPING TEMPLATES",
            Rect::new(cx + state.px(14), y, cw, state.px(18)),
            fonts.caption,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        y += state.px(22);

        let row_h = state.px(74);
        round_rect_fill(hdc, Rect::new(cx, y, cw, row_h * 2), state.px(22), p.bg_cell, Some(p.separator));

        let pad = state.px(16);
        draw_text(
            hdc,
            "dev-default",
            Rect::new(cx + pad, y + state.px(14), cw - state.px(180), state.px(20)),
            fonts.headline,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            "Escape (Back), F1 (Home), PageUp/Down (Scroll), Enter (Tap center)",
            Rect::new(cx + pad, y + state.px(36), cw - state.px(180), state.px(22)),
            fonts.footnote,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_button(
            hdc,
            state,
            Rect::new(cx + cw - state.px(144), y + (row_h - state.px(32)) / 2, state.px(128), state.px(32)),
            "Save Dev Keymap",
            fonts.caption,
            p.accent_fill,
            p.accent_fill_hover,
            p.white,
            None,
            HitAction::SaveKeymapDev,
        );

        hline(hdc, cx + pad, cx + cw - pad, y + row_h, p.separator);

        let y2 = y + row_h;
        draw_text(
            hdc,
            "wasd-lite",
            Rect::new(cx + pad, y2 + state.px(14), cw - state.px(180), state.px(20)),
            fonts.headline,
            p.label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            "WASD (Virtual joystick), Space (Primary action tap), Escape (Back)",
            Rect::new(cx + pad, y2 + state.px(36), cw - state.px(180), state.px(22)),
            fonts.footnote,
            p.label_2,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_button(
            hdc,
            state,
            Rect::new(cx + cw - state.px(144), y2 + (row_h - state.px(32)) / 2, state.px(128), state.px(32)),
            "Save WASD Keymap",
            fonts.caption,
            p.fill_2,
            p.bg_hover,
            p.label,
            Some(p.separator),
            HitAction::SaveKeymapWasd,
        );
    }

    fn execute_action(hwnd: Hwnd, state: &mut AppState, action: HitAction) {
        match action {
            HitAction::SwitchTab(tab) => {
                state.tab = tab;
                state.hover_idx = None;
                if tab == Tab::Devices {
                    state.refresh_devices();
                } else if tab == Tab::Instances {
                    state.instances = list_instances().unwrap_or_default();
                }
            }
            HitAction::RunDiagnostics => {
                state.refresh_all();
                match vmm::run_serial_selftest() {
                    Ok(vm) => {
                        let ms = vm.elapsed_us as f64 / 1000.0;
                        state.vm_probe_text = Some((
                            true,
                            format!(
                                "{} -> \"{}\" ({} exits: {} IN / {} OUT, {:.2} ms)",
                                vm.backend,
                                vm.serial_output,
                                vm.vm_exits,
                                vm.io_reads,
                                vm.io_writes,
                                ms
                            ),
                        ));
                        state.show_toast(
                            hwnd,
                            format!("{} guest booted in {:.2} ms", vm.backend, ms),
                        );
                    }
                    Err(e) => {
                        let probe = hypervisor::probe_partition();
                        state.vm_probe_text = Some((probe.success, format!("{e}")));
                        state.show_toast(hwnd, "Diagnostics updated — see VM note".into());
                    }
                }
            }
            HitAction::CreateInstance => {
                let existing: Vec<String> =
                    state.instances.iter().map(|i| i.config.name.clone()).collect();
                let mut idx = 1;
                let name = loop {
                    let cand = format!("app-{idx}");
                    if !existing.contains(&cand) {
                        break cand;
                    }
                    idx += 1;
                };
                let port = next_available_adb_port();
                match create_instance(&name, Preset::UltraLight, |c| {
                    c.adb_port = port;
                }) {
                    Ok(inst) => {
                        state.instances = list_instances().unwrap_or_default();
                        state.show_toast(
                            hwnd,
                            format!(
                                "Created '{}' ({} MiB RAM, sparse 1 GiB disk)",
                                inst.config.name, inst.config.ram_mb
                            ),
                        );
                    }
                    Err(e) => state.show_toast(hwnd, format!("Create failed: {e}")),
                }
            }
            HitAction::CloneInstance(src) => {
                let existing: Vec<String> =
                    state.instances.iter().map(|i| i.config.name.clone()).collect();
                let mut idx = 2;
                let dst = loop {
                    let cand = format!("{src}-{idx}");
                    if !existing.contains(&cand) {
                        break cand;
                    }
                    idx += 1;
                };
                match clone_instance(&src, &dst) {
                    Ok(inst) => {
                        state.instances = list_instances().unwrap_or_default();
                        state.show_toast(
                            hwnd,
                            format!("Cloned '{}' -> '{}'", src, inst.config.name),
                        );
                    }
                    Err(e) => state.show_toast(hwnd, format!("Clone failed: {e}")),
                }
            }
            HitAction::RemoveInstance(name) => match remove_instance(&name) {
                Ok(_) => {
                    state.instances = list_instances().unwrap_or_default();
                    state.show_toast(hwnd, format!("Removed instance '{name}'"));
                }
                Err(e) => state.show_toast(hwnd, format!("Remove failed: {e}")),
            },
            HitAction::RefreshDevices => {
                state.refresh_devices();
                state.show_toast(
                    hwnd,
                    format!("{} adb device(s) detected", state.devices.len()),
                );
            }
            HitAction::SaveKeymapDev => match KeymapProfile::default_dev().save() {
                Ok(p) => state.show_toast(hwnd, format!("Saved {}", p.file_name().unwrap_or_default().to_string_lossy())),
                Err(e) => state.show_toast(hwnd, format!("Save failed: {e}")),
            },
            HitAction::SaveKeymapWasd => match KeymapProfile::default_wasd().save() {
                Ok(p) => state.show_toast(hwnd, format!("Saved {}", p.file_name().unwrap_or_default().to_string_lossy())),
                Err(e) => state.show_toast(hwnd, format!("Save failed: {e}")),
            },
        }
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }

    fn low_word_i32(lp: Lparam) -> i32 {
        (lp as u16) as i16 as i32
    }

    fn high_word_i32(lp: Lparam) -> i32 {
        (((lp >> 16) & 0xFFFF) as u16) as i16 as i32
    }

    extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult {
        let state_ptr = unsafe { *ptr::addr_of!(STATE) };
        if state_ptr.is_null() {
            return unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) };
        }
        let state = unsafe { &mut *state_ptr };

        match msg {
            WM_ERASEBKGND => 1,
            WM_GETMINMAXINFO => unsafe {
                let mmi = &mut *(l_param as *mut MinMaxInfo);
                mmi.pt_min_track_size.x = state.px(740);
                mmi.pt_min_track_size.y = state.px(480);
                0
            },
            WM_SETTINGCHANGE => {
                state.palette = detect_system_palette();
                apply_dwm_chrome(hwnd, state.palette.dark);
                unsafe {
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
                0
            }
            WM_DPICHANGED => unsafe {
                let new_dpi = (w_param & 0xFFFF) as i32;
                if new_dpi > 0 {
                    state.dpi = new_dpi;
                }
                let suggested = &*(l_param as *const Rect);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.width(),
                    suggested.height(),
                    0x0014,
                );
                InvalidateRect(hwnd, ptr::null(), 0);
                0
            },
            WM_SIZE => unsafe {
                InvalidateRect(hwnd, ptr::null(), 0);
                0
            },
            WM_MOUSEMOVE => {
                let x = low_word_i32(l_param);
                let y = high_word_i32(l_param);
                let hit = state.hits.iter().position(|h| h.rect.contains(x, y));
                if hit != state.hover_idx {
                    state.hover_idx = hit;
                    unsafe {
                        let cursor = LoadCursorW(
                            ptr::null_mut(),
                            (if hit.is_some() { IDC_HAND } else { IDC_ARROW }) as *const u16,
                        );
                        SetCursor(cursor);
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                } else if hit.is_some() {
                    unsafe {
                        SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND as *const u16));
                    }
                }
                0
            }
            WM_LBUTTONDOWN => {
                let x = low_word_i32(l_param);
                let y = high_word_i32(l_param);
                state.pressed_idx = state.hits.iter().position(|h| h.rect.contains(x, y));
                0
            }
            WM_LBUTTONUP => {
                let x = low_word_i32(l_param);
                let y = high_word_i32(l_param);
                let released = state.hits.iter().position(|h| h.rect.contains(x, y));
                let pressed = state.pressed_idx.take();
                if let (Some(p_idx), Some(r_idx)) = (pressed, released) {
                    if p_idx == r_idx {
                        if let Some(region) = state.hits.get(r_idx) {
                            let action = region.action.clone();
                            execute_action(hwnd, state, action);
                        }
                    }
                }
                0
            }
            WM_KEYDOWN => {
                match w_param {
                    VK_1 => execute_action(hwnd, state, HitAction::SwitchTab(Tab::Overview)),
                    VK_2 => execute_action(hwnd, state, HitAction::SwitchTab(Tab::Instances)),
                    VK_3 => execute_action(hwnd, state, HitAction::SwitchTab(Tab::Devices)),
                    VK_4 => execute_action(hwnd, state, HitAction::SwitchTab(Tab::Keymaps)),
                    VK_F5 | VK_R => execute_action(hwnd, state, HitAction::RunDiagnostics),
                    _ => {}
                }
                0
            }
            WM_TIMER => {
                if w_param == TOAST_TIMER_ID {
                    state.toast = None;
                    unsafe {
                        KillTimer(hwnd, TOAST_TIMER_ID);
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                }
                0
            }
            WM_PAINT => unsafe {
                let mut ps: PaintStruct = mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = Rect::default();
                GetClientRect(hwnd, &mut rc);
                let w = rc.width().max(1);
                let h = rc.height().max(1);

                let mem_dc = CreateCompatibleDC(hdc);
                let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                let old_bmp = SelectObject(mem_dc, mem_bmp);
                render(mem_dc, w, h, state);
                BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old_bmp);
                DeleteObject(mem_bmp);
                DeleteDC(mem_dc);
                EndPaint(hwnd, &ps);
                0
            },
            WM_DESTROY => unsafe {
                PostQuitMessage(0);
                0
            },
            _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
        }
    }

    enable_per_monitor_dpi();

    let mut state = Box::new(AppState::new(96));
    unsafe {
        *ptr::addr_of_mut!(STATE) = state.as_mut();
        let h_instance = GetModuleHandleW(ptr::null());
        let class_name = to_wide("DroidletHigWindow");
        let title = to_wide("droidlet");

        let wc = WndClassW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfn_wnd_proc: wnd_proc,
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: ptr::null_mut(),
            h_cursor: LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16),
            hbr_background: ptr::null_mut(),
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            *ptr::addr_of_mut!(STATE) = ptr::null_mut();
            return Err("RegisterClassW failed".into());
        }

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            580,
            ptr::null_mut(),
            ptr::null_mut(),
            h_instance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            *ptr::addr_of_mut!(STATE) = ptr::null_mut();
            return Err("CreateWindowExW failed".into());
        }

        state.dpi = query_window_dpi(hwnd);
        apply_dwm_chrome(hwnd, state.palette.dark);
        InvalidateRect(hwnd, ptr::null(), 0);

        let mut msg: Msg = mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        *ptr::addr_of_mut!(STATE) = ptr::null_mut();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn open_status_window() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        Err("Native AppKit UI is planned; open ui/index.html (e.g. `open ui/index.html`) or use `droidlet doctor` / `droidlet vm-selftest` on macOS.".into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Native status window is currently Windows-only; open ui/index.html or use `droidlet doctor` on this OS.".into())
    }
}
