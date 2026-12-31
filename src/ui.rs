use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use windows::Win32::Foundation::{BOOL, COLORREF, HANDLE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget,
    ID2D1Factory, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AddFontMemResourceEx, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    BLENDFUNCTION, BeginPaint, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, EndPaint, GetDC, HBITMAP, HDC, PAINTSTRUCT, ReleaseDC, RemoveFontMemResourceEx,
    ScreenToClient, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
    GetClientRect, GetCursorPos, GetMessageW, GetWindowRect, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    InsertMenuW, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, MF_BYPOSITION, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, ULW_ALPHA,
    UnregisterClassW, UpdateLayeredWindow, WA_INACTIVE, WINDOWPOS, WM_ACTIVATE, WM_APP,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_POPUP,
};
use windows::core::{Interface, PCWSTR};

use crate::bluetooth::{AncMode, BluetoothController, BtConfig, WM_APP_DATA_UPDATED};
use crate::dock::{DockEdge, DockHook, DockPlacement, WM_APP_DOCK_CHANGED, compute_placement};
use crate::look::{LookSnapshot, LookWatcher, Rgba, ThemeKind, WM_APP_LOOK_UPDATED};
use crate::settings::{AppSettings, PillPosition, set_autostart};

pub const CONTROLLER_CLASS_NAME: &str = "CMFBudsAddonControllerWnd";
pub const WM_APP_SHOW_FLYOUT: u32 = WM_APP + 104;
pub const WM_APP_QUIT: u32 = WM_APP + 105;

const IDT_TICK_TIMER: usize = 1001;

// Embedded assets so cmfbuds.exe is a single self-contained binary
const PNG_LEFT: &[u8] = include_bytes!("../assets/espeon_white_left.png");
const PNG_RIGHT: &[u8] = include_bytes!("../assets/espeon_white_right.png");
const PNG_CASE: &[u8] = include_bytes!("../assets/espeon_case.png");
const FONT_NDOT: &[u8] = include_bytes!("../assets/fonts/ndot_57.otf");
const FONT_NTYPE: &[u8] = include_bytes!("../assets/fonts/ntype82_regular.otf");

// Menu command IDs
const CMD_SYNC: u32 = 201;
const CMD_OPEN_FLYOUT: u32 = 202;
const CMD_POS_LEFT: u32 = 203;
const CMD_POS_RIGHT: u32 = 204;
const CMD_TOGGLE_CASE: u32 = 205;
const CMD_TOGGLE_HIDE_OFFLINE: u32 = 206;
const CMD_TOGGLE_FOLLOW_LOOK: u32 = 207;
const CMD_TOGGLE_AUTOSTART: u32 = 208;
const CMD_QUIT: u32 = 209;

thread_local! {
    static APP: RefCell<Option<UiApp>> = const { RefCell::new(None) };
}

struct UiApp {
    bt: BluetoothController,
    look_watcher: LookWatcher,
    settings: AppSettings,
    dock_hook: Option<DockHook>,

    ctrl_hwnd: HWND,
    pill_hwnd: HWND,
    flyout_hwnd: HWND,
    taskbar_created_msg: u32,

    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    wic_factory: IWICImagingFactory,

    pill_rt: Option<ID2D1DCRenderTarget>,
    pill_dc: HDC,
    pill_dib: HBITMAP,
    pill_bits: *mut u32,
    pill_dib_w: i32,
    pill_dib_h: i32,
    pill_bmp_left: Option<ID2D1Bitmap>,
    pill_bmp_right: Option<ID2D1Bitmap>,
    pill_bmp_case: Option<ID2D1Bitmap>,

    flyout_rt: Option<ID2D1DCRenderTarget>,
    flyout_dc: HDC,
    flyout_dib: HBITMAP,
    flyout_dib_w: i32,
    flyout_dib_h: i32,
    flyout_bmp_left: Option<ID2D1Bitmap>,
    flyout_bmp_right: Option<ID2D1Bitmap>,
    flyout_bmp_case: Option<ID2D1Bitmap>,

    last_placement: Option<DockPlacement>,
    pill_hovered: bool,
    flyout_hovered_btn: u8,
    flyout_pressed_btn: u8,

    font_handles: Vec<HANDLE>,
}

impl UiApp {
    fn active_look(&self) -> LookSnapshot {
        if self.settings.follow_rustyfiles_look {
            self.look_watcher.snapshot()
        } else {
            LookSnapshot::default_for(ThemeKind::Dark)
        }
    }

    fn effective_dpi(&self) -> u32 {
        self.last_placement.map(|p| p.dpi).unwrap_or(96)
    }

    fn pill_logical_size(&self) -> (i32, i32) {
        let st = self.bt.snapshot();
        let show_case = self.settings.show_case_battery && st.battery_case.is_some();
        let w = if show_case { 194 } else { 138 };
        (w, 34)
    }

    fn update_pill_position_and_render(&mut self) {
        let st = self.bt.snapshot();
        if self.settings.hide_when_disconnected && (!st.connected || !st.has_data) {
            unsafe {
                if IsWindowVisible(self.pill_hwnd).as_bool() {
                    let _ = ShowWindow(self.pill_hwnd, SW_HIDE);
                }
            }
            return;
        }

        let (lw, lh) = self.pill_logical_size();
        let own = [self.ctrl_hwnd, self.pill_hwnd, self.flyout_hwnd];
        let placement = compute_placement(
            lw,
            lh,
            self.settings.pill_position,
            self.settings.pill_offset_x,
            self.settings.pill_offset_y,
            &own,
        );

        let Some(pl) = placement else {
            unsafe {
                if IsWindowVisible(self.pill_hwnd).as_bool() {
                    let _ = ShowWindow(self.pill_hwnd, SW_HIDE);
                }
            }
            return;
        };

        DockHook::sync(&mut self.dock_hook, self.ctrl_hwnd, pl.dock_pid);

        if !pl.visible {
            self.last_placement = Some(pl);
            unsafe {
                if IsWindowVisible(self.pill_hwnd).as_bool() {
                    let _ = ShowWindow(self.pill_hwnd, SW_HIDE);
                }
                if IsWindowVisible(self.flyout_hwnd).as_bool() {
                    let _ = ShowWindow(self.flyout_hwnd, SW_HIDE);
                }
            }
            return;
        }

        let changed = self.last_placement.is_none_or(|prev| {
            prev.x != pl.x
                || prev.y != pl.y
                || prev.width != pl.width
                || prev.height != pl.height
                || prev.has_backdrop != pl.has_backdrop
                || !prev.visible
        });
        self.last_placement = Some(pl);

        unsafe {
            let is_vis = IsWindowVisible(self.pill_hwnd).as_bool();
            if changed || !is_vis {
                let _ = SetWindowPos(
                    self.pill_hwnd,
                    HWND_TOPMOST,
                    pl.x,
                    pl.y,
                    pl.width,
                    pl.height,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    self.pill_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        self.render_pill();
    }

    fn ensure_pill_resources(&mut self) -> bool {
        if self.pill_rt.is_some() {
            return true;
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let Ok(rt) = (unsafe { self.d2d_factory.CreateDCRenderTarget(&props) }) else {
            return false;
        };
        let base_rt: ID2D1RenderTarget = rt.cast().unwrap();
        self.pill_bmp_left = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_LEFT, 72);
        self.pill_bmp_right = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_RIGHT, 72);
        self.pill_bmp_case = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_CASE, 72);
        self.pill_rt = Some(rt);
        true
    }

    fn render_pill(&mut self) {
        if !self.ensure_pill_resources() {
            return;
        }
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(self.pill_hwnd, &mut rc).is_err() } {
            return;
        }
        let width = rc.right - rc.left;
        let height = rc.bottom - rc.top;
        if width <= 0 || height <= 0 {
            return;
        }

        if self.pill_dc.0.is_null() {
            self.pill_dc = unsafe { CreateCompatibleDC(HDC::default()) };
        }
        if self.pill_dib.0.is_null() || self.pill_dib_w != width || self.pill_dib_h != height {
            if !self.pill_dib.0.is_null() {
                unsafe {
                    let _ = DeleteObject(self.pill_dib);
                }
                self.pill_dib = HBITMAP::default();
                self.pill_bits = null_mut();
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let dib = unsafe { CreateDIBSection(self.pill_dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) };
            if let Ok(dib) = dib {
                unsafe {
                    SelectObject(self.pill_dc, dib);
                }
                self.pill_dib = dib;
                self.pill_bits = bits as *mut u32;
                self.pill_dib_w = width;
                self.pill_dib_h = height;
            } else {
                return;
            }
        }

        let Some(rt) = self.pill_rt.clone() else {
            return;
        };
        let state = self.bt.snapshot();
        let look = self.active_look();
        let dpi_scale = self.effective_dpi() as f32 / 96.0;
        let standalone_island = self
            .last_placement
            .is_some_and(|p| p.is_rustyfiles_dock && !p.has_backdrop);

        let target_rc = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        if unsafe { rt.BindDC(self.pill_dc, &target_rc).is_err() } {
            return;
        }

        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let w_f = width as f32;
            let h_f = height as f32;

            // In 3-island RustyFiles Dock mode, draw a subtle matching glass-like pill plate
            if standalone_island {
                let plate_col = if look.theme.is_dark() {
                    look.window.with_alpha(0.58)
                } else {
                    look.window.with_alpha(0.76)
                };
                if let Ok(bg_brush) = rt.CreateSolidColorBrush(&to_d2d(plate_col), None) {
                    let r = 10.0 * dpi_scale;
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 0.5,
                            top: 0.5,
                            right: w_f - 0.5,
                            bottom: h_f - 0.5,
                        },
                        radiusX: r,
                        radiusY: r,
                    };
                    rt.FillRoundedRectangle(&rr, &bg_brush);
                    if let Ok(border_brush) = rt.CreateSolidColorBrush(&to_d2d(look.border), None) {
                        rt.DrawRoundedRectangle(&rr, &border_brush, 1.0, None);
                    }
                }
            }

            if self.pill_hovered {
                if let Ok(hover_brush) = rt.CreateSolidColorBrush(&to_d2d(look.hover), None) {
                    let r = if standalone_island { 10.0 } else { 6.0 } * dpi_scale;
                    let pad = if standalone_island { 0.5 } else { 2.0 * dpi_scale };
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pad,
                            top: pad,
                            right: w_f - pad,
                            bottom: h_f - pad,
                        },
                        radiusX: r,
                        radiusY: r,
                    };
                    rt.FillRoundedRectangle(&rr, &hover_brush);
                }
            }

            let text_col = if state.connected {
                look.text
            } else {
                look.text_secondary
            };
            if let Ok(text_brush) = rt.CreateSolidColorBrush(&to_d2d(text_col), None) {
                let font_name = if self.settings.use_nothing_fonts {
                    "Ndot 57"
                } else {
                    look.font.as_str()
                };
                let font_size = 13.0 * dpi_scale * look.text_scale();
                let fmt = create_text_format(&self.dwrite_factory, font_name, font_size, false);

                let mut cur_x = 8.0 * dpi_scale;
                let icon_sz = 20.0 * dpi_scale;
                let icon_y = (h_f - icon_sz) / 2.0;

                let draw_bud = |bmp: &Option<ID2D1Bitmap>, pct: Option<u8>, chg: bool, x: &mut f32| {
                    if let Some(b) = bmp {
                        draw_aspect_bitmap(&rt, b, *x, icon_y, icon_sz, icon_sz);
                    }
                    *x += icon_sz + 4.0 * dpi_scale;
                    let label = match pct {
                        Some(p) if chg => format!("{p}%⚡"),
                        Some(p) => format!("{p}%"),
                        None => "--%".to_string(),
                    };
                    if let Some(ref f) = fmt {
                        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                        let wide: Vec<u16> = label.encode_utf16().collect();
                        let txt_rc = D2D_RECT_F {
                            left: *x,
                            top: 0.0,
                            right: *x + 44.0 * dpi_scale,
                            bottom: h_f,
                        };
                        rt.DrawText(
                            &wide,
                            f,
                            &txt_rc,
                            &text_brush,
                            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    *x += 40.0 * dpi_scale;
                };

                draw_bud(&self.pill_bmp_left, state.battery_left, state.charging_left, &mut cur_x);
                draw_bud(&self.pill_bmp_right, state.battery_right, state.charging_right, &mut cur_x);
                if self.settings.show_case_battery && state.battery_case.is_some() {
                    draw_bud(&self.pill_bmp_case, state.battery_case, state.charging_case, &mut cur_x);
                }
            }

            let _ = rt.EndDraw(None, None);
        }

        // Alpha=1 on transparent pixels so the entire pill catches clicks cleanly
        if !self.pill_bits.is_null() {
            let total = (width * height) as usize;
            let slice = unsafe { std::slice::from_raw_parts_mut(self.pill_bits, total) };
            for px in slice {
                if (*px & 0xFF00_0000) == 0 {
                    *px = 0x0100_0000;
                }
            }
        }

        unsafe {
            let screen_dc = GetDC(HWND::default());
            let pt_dst = POINT { x: rc.left, y: rc.top };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: width,
                cy: height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.pill_hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&sz),
                self.pill_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(HWND::default(), screen_dc);
        }
    }

    fn apply_flyout_backdrop(&self) {
        let look = self.active_look();
        let dark = BOOL::from(look.theme.is_dark());
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.flyout_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const BOOL as *const c_void,
                size_of::<BOOL>() as u32,
            );
        }
    }

    fn ensure_flyout_resources(&mut self) -> bool {
        if self.flyout_rt.is_some() {
            return true;
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let Ok(rt) = (unsafe { self.d2d_factory.CreateDCRenderTarget(&props) }) else {
            return false;
        };
        let base_rt: ID2D1RenderTarget = rt.cast().unwrap();
        self.flyout_bmp_left = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_LEFT, 256);
        self.flyout_bmp_right = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_RIGHT, 256);
        self.flyout_bmp_case = load_bitmap_from_memory(&base_rt, &self.wic_factory, PNG_CASE, 256);
        self.flyout_rt = Some(rt);
        true
    }

    fn render_flyout(&mut self) {
        if !self.ensure_flyout_resources() {
            return;
        }
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(self.flyout_hwnd, &mut rc).is_err() } {
            return;
        }
        let w_px = rc.right - rc.left;
        let h_px = rc.bottom - rc.top;
        if w_px <= 0 || h_px <= 0 {
            return;
        }

        if self.flyout_dc.0.is_null() {
            self.flyout_dc = unsafe { CreateCompatibleDC(HDC::default()) };
        }
        if self.flyout_dib.0.is_null() || self.flyout_dib_w != w_px || self.flyout_dib_h != h_px {
            if !self.flyout_dib.0.is_null() {
                unsafe {
                    let _ = DeleteObject(self.flyout_dib);
                }
                self.flyout_dib = HBITMAP::default();
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w_px,
                    biHeight: -h_px,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let Ok(dib) = (unsafe { CreateDIBSection(self.flyout_dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) }) else {
                return;
            };
            unsafe {
                SelectObject(self.flyout_dc, dib);
            }
            self.flyout_dib = dib;
            self.flyout_dib_w = w_px;
            self.flyout_dib_h = h_px;
        }

        let Some(rt) = self.flyout_rt.clone() else {
            return;
        };
        let target_rc = RECT { left: 0, top: 0, right: w_px, bottom: h_px };
        if unsafe { rt.BindDC(self.flyout_dc, &target_rc).is_err() } {
            return;
        }

        let width = w_px as f32;
        let height = h_px as f32;
        let s = self.effective_dpi() as f32 / 96.0;

        let state = self.bt.snapshot();
        let look = self.active_look();
        let txt_scale = look.text_scale();
        let layout = flyout_layout(width, height, s);
        let is_ru = look.language.to_ascii_lowercase().starts_with("ru");

        let (lbl_connected, lbl_offline, lbl_left, lbl_right, lbl_case, lbl_nc, lbl_anc, lbl_trans, lbl_off, lbl_sync) =
            if is_ru {
                (
                    "Подключено",
                    "Не подключено",
                    "Левый",
                    "Правый",
                    "Кейс",
                    "Шумоподавление",
                    "Активное",
                    "Прозрачность",
                    "Выкл",
                    "Обновить и подключиться",
                )
            } else {
                (
                    "Connected",
                    "Offline",
                    "Left",
                    "Right",
                    "Case",
                    "Noise control",
                    "ANC",
                    "Transparent",
                    "Off",
                    "Reconnect & Sync",
                )
            };

        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));

            // RustyFiles rounded panel surface + 1px hairline border
            let panel_bg = if look.theme == ThemeKind::Black {
                Rgba::new(0.05, 0.05, 0.06, 0.96)
            } else if look.theme.is_dark() {
                Rgba::new(0.125, 0.125, 0.135, 0.94)
            } else {
                Rgba::new(0.96, 0.96, 0.97, 0.95)
            };
            let outer_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.5, top: 0.5, right: width - 0.5, bottom: height - 0.5 },
                radiusX: 12.0 * s,
                radiusY: 12.0 * s,
            };
            if let Ok(bg_brush) = rt.CreateSolidColorBrush(&to_d2d(panel_bg), None) {
                rt.FillRoundedRectangle(&outer_rr, &bg_brush);
            }
            if let Ok(outer_border) = rt.CreateSolidColorBrush(&to_d2d(look.border), None) {
                rt.DrawRoundedRectangle(&outer_rr, &outer_border, 1.0, None);
            }

            let Ok(text_brush) = rt.CreateSolidColorBrush(&to_d2d(look.text), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(muted_brush) = rt.CreateSolidColorBrush(&to_d2d(look.text_secondary), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(card_brush) = rt.CreateSolidColorBrush(&to_d2d(look.card.with_alpha(if look.theme.is_dark() { 0.62 } else { 0.78 })), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(border_brush) = rt.CreateSolidColorBrush(&to_d2d(look.border), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(divider_brush) = rt.CreateSolidColorBrush(&to_d2d(look.divider), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(accent_brush) = rt.CreateSolidColorBrush(&to_d2d(look.accent), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(accent_text_brush) = rt.CreateSolidColorBrush(&to_d2d(look.accent_text), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(danger_brush) = rt.CreateSolidColorBrush(&to_d2d(look.danger), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(hover_brush) = rt.CreateSolidColorBrush(&to_d2d(look.hover), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(pressed_brush) = rt.CreateSolidColorBrush(&to_d2d(look.pressed), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };
            let Ok(track_brush) = rt.CreateSolidColorBrush(&to_d2d(look.content.with_alpha(if look.theme.is_dark() { 0.55 } else { 0.45 })), None) else {
                let _ = rt.EndDraw(None, None);
                return;
            };

            let ui_font = look.font.as_str();
            let fmt_title = create_text_format(&self.dwrite_factory, ui_font, 15.0 * s * txt_scale, true);
            let fmt_badge = create_text_format(&self.dwrite_factory, ui_font, 11.5 * s * txt_scale, false);
            let fmt_label = create_text_format(&self.dwrite_factory, ui_font, 12.0 * s * txt_scale, false);
            let fmt_pct = create_text_format(&self.dwrite_factory, ui_font, 15.5 * s * txt_scale, true);
            let fmt_btn = create_text_format(&self.dwrite_factory, ui_font, 12.5 * s * txt_scale, true);

            let pad = 16.0 * s;

            // --- 1. Header bar (RustyFiles Control Centre style) ---
            if let Some(ref f) = fmt_title {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                draw_text(
                    &rt,
                    &state.device_name,
                    f,
                    D2D_RECT_F { left: pad, top: 12.0 * s, right: width - 130.0 * s, bottom: 42.0 * s },
                    &text_brush,
                );
            }

            // Status pill badge on the right
            let badge_w = if is_ru { 114.0 * s } else { 96.0 * s };
            let badge_h = 24.0 * s;
            let badge_rc = D2D_RECT_F {
                left: width - pad - badge_w,
                top: 15.0 * s,
                right: width - pad,
                bottom: 15.0 * s + badge_h,
            };
            let badge_rr = D2D1_ROUNDED_RECT { rect: badge_rc, radiusX: badge_h / 2.0, radiusY: badge_h / 2.0 };
            rt.FillRoundedRectangle(&badge_rr, &card_brush);
            rt.DrawRoundedRectangle(&badge_rr, &border_brush, 1.0, None);
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: badge_rc.left + 11.0 * s, y: (badge_rc.top + badge_rc.bottom) / 2.0 },
                    radiusX: 3.2 * s,
                    radiusY: 3.2 * s,
                },
                if state.connected { &accent_brush } else { &muted_brush },
            );
            if let Some(ref f) = fmt_badge {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                draw_text(
                    &rt,
                    if state.connected { lbl_connected } else { lbl_offline },
                    f,
                    D2D_RECT_F { left: badge_rc.left + 20.0 * s, top: badge_rc.top, right: badge_rc.right - 6.0 * s, bottom: badge_rc.bottom },
                    if state.connected { &text_brush } else { &muted_brush },
                );
            }

            // Header divider
            rt.FillRectangle(
                &D2D_RECT_F { left: pad, top: 48.0 * s, right: width - pad, bottom: 49.0 * s },
                &divider_brush,
            );

            // --- 2. Battery Cards (3 RustyFiles rounded cards) ---
            let card_gap = 8.0 * s;
            let card_w = (width - pad * 2.0 - card_gap * 2.0) / 3.0;
            let card_y = 60.0 * s;
            let card_h = 122.0 * s;
            let card_r = 8.0 * s; // radius::MEDIUM

            let cols = [
                (lbl_left, &self.flyout_bmp_left, state.battery_left, state.charging_left),
                (lbl_right, &self.flyout_bmp_right, state.battery_right, state.charging_right),
                (lbl_case, &self.flyout_bmp_case, state.battery_case, state.charging_case),
            ];

            for (idx, (lbl, bmp, pct, chg)) in cols.iter().enumerate() {
                let x = pad + (card_w + card_gap) * (idx as f32);
                let c_rc = D2D_RECT_F { left: x, top: card_y, right: x + card_w, bottom: card_y + card_h };
                let c_rr = D2D1_ROUNDED_RECT { rect: c_rc, radiusX: card_r, radiusY: card_r };
                rt.FillRoundedRectangle(&c_rr, &card_brush);
                rt.DrawRoundedRectangle(&c_rr, &border_brush, 1.0, None);

                if let Some(b) = bmp {
                    draw_aspect_bitmap(&rt, b, x + 10.0 * s, card_y + 10.0 * s, card_w - 20.0 * s, 52.0 * s);
                }

                if let Some(ref f) = fmt_label {
                    let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    draw_text(
                        &rt,
                        lbl,
                        f,
                        D2D_RECT_F { left: x, top: card_y + 66.0 * s, right: x + card_w, bottom: card_y + 82.0 * s },
                        &muted_brush,
                    );
                }

                let pct_str = match pct {
                    Some(p) if *chg => format!("{p}%⚡"),
                    Some(p) => format!("{p}%"),
                    None => "--%".to_string(),
                };
                if let Some(ref f) = fmt_pct {
                    let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    draw_text(
                        &rt,
                        &pct_str,
                        f,
                        D2D_RECT_F { left: x, top: card_y + 82.0 * s, right: x + card_w, bottom: card_y + 104.0 * s },
                        if pct.is_some() { &text_brush } else { &muted_brush },
                    );
                }

                // Rounded 4px battery progress bar
                let bar_pad = 14.0 * s;
                let bar_w = card_w - bar_pad * 2.0;
                let bar_y = card_y + card_h - 12.0 * s;
                let bar_h = 4.0 * s;
                let track_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: x + bar_pad, top: bar_y, right: x + bar_pad + bar_w, bottom: bar_y + bar_h },
                    radiusX: bar_h / 2.0,
                    radiusY: bar_h / 2.0,
                };
                rt.FillRoundedRectangle(&track_rr, &hover_brush);
                if let Some(p) = pct {
                    if *p > 0 {
                        let fill_w = (bar_w * (*p as f32) / 100.0).clamp(bar_h, bar_w);
                        let fill_rr = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: x + bar_pad, top: bar_y, right: x + bar_pad + fill_w, bottom: bar_y + bar_h },
                            radiusX: bar_h / 2.0,
                            radiusY: bar_h / 2.0,
                        };
                        let fill_brush = if *p <= 20 && !*chg { &danger_brush } else { &accent_brush };
                        rt.FillRoundedRectangle(&fill_rr, fill_brush);
                    }
                }
            }

            // --- 3. Noise Control Card (RustyFiles segmented control) ---
            let nc_card = D2D_RECT_F {
                left: pad,
                top: 192.0 * s,
                right: width - pad,
                bottom: 266.0 * s,
            };
            let nc_rr = D2D1_ROUNDED_RECT { rect: nc_card, radiusX: card_r, radiusY: card_r };
            rt.FillRoundedRectangle(&nc_rr, &card_brush);
            rt.DrawRoundedRectangle(&nc_rr, &border_brush, 1.0, None);

            if let Some(ref f) = fmt_label {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                draw_text(
                    &rt,
                    lbl_nc,
                    f,
                    D2D_RECT_F { left: nc_card.left + 12.0 * s, top: nc_card.top + 6.0 * s, right: nc_card.right - 12.0 * s, bottom: nc_card.top + 24.0 * s },
                    &muted_brush,
                );
            }

            // Inner segmented track
            let seg_track = D2D_RECT_F {
                left: nc_card.left + 8.0 * s,
                top: layout.anc_btn.top - 2.0 * s,
                right: nc_card.right - 8.0 * s,
                bottom: layout.anc_btn.bottom + 2.0 * s,
            };
            let seg_track_rr = D2D1_ROUNDED_RECT { rect: seg_track, radiusX: 6.0 * s, radiusY: 6.0 * s };
            rt.FillRoundedRectangle(&seg_track_rr, &track_brush);

            let buttons = [
                (1u8, AncMode::Anc, lbl_anc, layout.anc_btn),
                (2u8, AncMode::Transparency, lbl_trans, layout.trans_btn),
                (3u8, AncMode::Off, lbl_off, layout.off_btn),
            ];
            for (idx, mode, label, rect) in buttons {
                let active = state.anc_mode == mode;
                let hovered = self.flyout_hovered_btn == idx;
                let pressed = self.flyout_pressed_btn == idx;
                let rr = D2D1_ROUNDED_RECT { rect, radiusX: 5.0 * s, radiusY: 5.0 * s };

                if active {
                    rt.FillRoundedRectangle(&rr, &accent_brush);
                } else if pressed {
                    rt.FillRoundedRectangle(&rr, &pressed_brush);
                } else if hovered {
                    rt.FillRoundedRectangle(&rr, &hover_brush);
                }

                if let Some(ref f) = fmt_btn {
                    let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let ink = if active {
                        &accent_text_brush
                    } else if hovered {
                        &text_brush
                    } else {
                        &muted_brush
                    };
                    draw_text(&rt, label, f, rect, ink);
                }
            }

            // --- 4. Footer Fluent Action Button ---
            let sync_hovered = self.flyout_hovered_btn == 4;
            let sync_pressed = self.flyout_pressed_btn == 4;
            let sync_rr = D2D1_ROUNDED_RECT { rect: layout.sync_btn, radiusX: 6.0 * s, radiusY: 6.0 * s };
            if sync_pressed {
                rt.FillRoundedRectangle(&sync_rr, &pressed_brush);
            } else if sync_hovered {
                rt.FillRoundedRectangle(&sync_rr, &hover_brush);
            } else {
                rt.FillRoundedRectangle(&sync_rr, &card_brush);
            }
            rt.DrawRoundedRectangle(&sync_rr, &border_brush, 1.0, None);

            if let Some(ref f) = fmt_label {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                draw_text(
                    &rt,
                    lbl_sync,
                    f,
                    layout.sync_btn,
                    if sync_hovered || sync_pressed { &text_brush } else { &muted_brush },
                );
            }

            let _ = rt.EndDraw(None, None);

            let screen_dc = GetDC(HWND::default());
            let pt_dst = POINT { x: rc.left, y: rc.top };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: w_px, cy: h_px };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.flyout_hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&sz),
                self.flyout_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(HWND::default(), screen_dc);
        }
    }

    fn toggle_flyout(&mut self, force_show: bool) {
        unsafe {
            if !force_show && IsWindowVisible(self.flyout_hwnd).as_bool() {
                let _ = ShowWindow(self.flyout_hwnd, SW_HIDE);
                return;
            }
        }
        self.bt.trigger_sync();
        self.apply_flyout_backdrop();

        let dpi = self.effective_dpi();
        let s = dpi as f32 / 96.0;
        let fw = (368.0 * s).round() as i32;
        let fh = (324.0 * s).round() as i32;
        let gap = (10.0 * s).round() as i32;

        let (mut fx, mut fy, work) = if let Some(pl) = self.last_placement {
            let x = pl.x + (pl.width - fw) / 2;
            let y = match pl.edge {
                DockEdge::Top => pl.y + pl.height + gap,
                _ => pl.y - fh - gap,
            };
            (x, y, pl.work_rect)
        } else {
            (100, 100, RECT { left: 0, top: 0, right: 1920, bottom: 1040 })
        };

        let margin = (8.0 * s).round() as i32;
        fx = fx.clamp(work.left + margin, (work.right - fw - margin).max(work.left + margin));
        if fy < work.top + margin {
            fy = work.top + margin;
        }
        if fy + fh > work.bottom - margin {
            fy = (work.bottom - fh - margin).max(work.top + margin);
        }

        unsafe {
            let _ = SetWindowPos(self.flyout_hwnd, HWND_TOPMOST, fx, fy, fw, fh, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(self.flyout_hwnd);
        }
        self.render_flyout();
    }

    fn show_context_menu(&mut self) {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };

        let add_item = |pos: u32, id: usize, text: &str, checked: Option<bool>| {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let mut flags = MF_BYPOSITION | MF_STRING;
            if let Some(c) = checked {
                flags |= if c { MF_CHECKED } else { MF_UNCHECKED };
            }
            unsafe {
                let _ = InsertMenuW(hmenu, pos, flags, id, PCWSTR(wide.as_ptr()));
            }
        };
        let add_sep = |pos: u32| unsafe {
            let _ = InsertMenuW(hmenu, pos, MF_BYPOSITION | MF_SEPARATOR, 0, PCWSTR::null());
        };

        add_item(0, CMD_OPEN_FLYOUT as usize, "Open Controls Flyout", None);
        add_item(1, CMD_SYNC as usize, "Reconnect && Sync", None);
        add_sep(2);
        add_item(3, CMD_POS_LEFT as usize, "Dock Position: Left", Some(self.settings.pill_position == PillPosition::Left));
        add_item(4, CMD_POS_RIGHT as usize, "Dock Position: Right", Some(self.settings.pill_position == PillPosition::Right));
        add_sep(5);
        add_item(6, CMD_TOGGLE_CASE as usize, "Show Case Battery", Some(self.settings.show_case_battery));
        add_item(7, CMD_TOGGLE_HIDE_OFFLINE as usize, "Hide When Disconnected", Some(self.settings.hide_when_disconnected));
        add_item(8, CMD_TOGGLE_FOLLOW_LOOK as usize, "Follow RustyFiles Look", Some(self.settings.follow_rustyfiles_look));
        add_item(9, CMD_TOGGLE_AUTOSTART as usize, "Start with Windows", Some(self.settings.autostart));
        add_sep(10);
        add_item(11, CMD_QUIT as usize, "Quit", None);

        unsafe {
            let _ = SetForegroundWindow(self.pill_hwnd);
        }
        let cmd = unsafe {
            TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.pill_hwnd,
                None,
            )
            .0 as u32
        };
        unsafe {
            let _ = DestroyMenu(hmenu);
        }

        match cmd {
            CMD_OPEN_FLYOUT => self.toggle_flyout(false),
            CMD_SYNC => self.bt.trigger_reconnect(),
            CMD_POS_LEFT => {
                self.settings.pill_position = PillPosition::Left;
                self.settings.save();
                self.update_pill_position_and_render();
            }
            CMD_POS_RIGHT => {
                self.settings.pill_position = PillPosition::Right;
                self.settings.save();
                self.update_pill_position_and_render();
            }
            CMD_TOGGLE_CASE => {
                self.settings.show_case_battery = !self.settings.show_case_battery;
                self.settings.save();
                self.update_pill_position_and_render();
            }
            CMD_TOGGLE_HIDE_OFFLINE => {
                self.settings.hide_when_disconnected = !self.settings.hide_when_disconnected;
                self.settings.save();
                self.update_pill_position_and_render();
            }
            CMD_TOGGLE_FOLLOW_LOOK => {
                self.settings.follow_rustyfiles_look = !self.settings.follow_rustyfiles_look;
                self.settings.save();
                self.apply_flyout_backdrop();
                self.render_pill();
                if unsafe { IsWindowVisible(self.flyout_hwnd).as_bool() } {
                    self.render_flyout();
                }
            }
            CMD_TOGGLE_AUTOSTART => {
                self.settings.autostart = !self.settings.autostart;
                set_autostart(self.settings.autostart);
                self.settings.save();
            }
            CMD_QUIT => unsafe {
                PostQuitMessage(0);
            },
            _ => {}
        }
    }

    fn cleanup(&mut self) {
        self.dock_hook = None;
        self.bt.stop();
        self.look_watcher.stop();

        self.pill_bmp_left = None;
        self.pill_bmp_right = None;
        self.pill_bmp_case = None;
        self.pill_rt = None;
        self.flyout_bmp_left = None;
        self.flyout_bmp_right = None;
        self.flyout_bmp_case = None;
        self.flyout_rt = None;

        if !self.pill_dib.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.pill_dib);
            }
            self.pill_dib = HBITMAP::default();
            self.pill_bits = null_mut();
        }
        if !self.pill_dc.0.is_null() {
            unsafe {
                let _ = DeleteDC(self.pill_dc);
            }
            self.pill_dc = HDC::default();
        }
        if !self.flyout_dib.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.flyout_dib);
            }
            self.flyout_dib = HBITMAP::default();
        }
        if !self.flyout_dc.0.is_null() {
            unsafe {
                let _ = DeleteDC(self.flyout_dc);
            }
            self.flyout_dc = HDC::default();
        }
        for fh in self.font_handles.drain(..) {
            unsafe {
                let _ = RemoveFontMemResourceEx(fh);
            }
        }
    }
}

struct FlyoutLayout {
    anc_btn: D2D_RECT_F,
    trans_btn: D2D_RECT_F,
    off_btn: D2D_RECT_F,
    sync_btn: D2D_RECT_F,
}

fn flyout_layout(width: f32, height: f32, s: f32) -> FlyoutLayout {
    let pad = 16.0 * s;
    let inner_left = pad + 10.0 * s;
    let inner_right = width - pad - 10.0 * s;
    let btn_gap = 4.0 * s;
    let btn_w = (inner_right - inner_left - btn_gap * 2.0) / 3.0;
    let btn_y = 224.0 * s;
    let btn_h = 32.0 * s;

    let sync_h = 32.0 * s;
    let sync_y = height - pad - sync_h;

    FlyoutLayout {
        anc_btn: D2D_RECT_F { left: inner_left, top: btn_y, right: inner_left + btn_w, bottom: btn_y + btn_h },
        trans_btn: D2D_RECT_F { left: inner_left + btn_w + btn_gap, top: btn_y, right: inner_left + btn_w * 2.0 + btn_gap, bottom: btn_y + btn_h },
        off_btn: D2D_RECT_F { left: inner_left + (btn_w + btn_gap) * 2.0, top: btn_y, right: inner_right, bottom: btn_y + btn_h },
        sync_btn: D2D_RECT_F { left: pad, top: sync_y, right: width - pad, bottom: sync_y + sync_h },
    }
}

fn hit_test_flyout(hwnd: HWND, dpi: u32, x: f32, y: f32) -> u8 {
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc).is_err() } {
        return 0;
    }
    let width = (rc.right - rc.left) as f32;
    let height = (rc.bottom - rc.top) as f32;
    let s = dpi as f32 / 96.0;
    let l = flyout_layout(width, height, s);
    let inside = |r: D2D_RECT_F| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    if inside(l.anc_btn) {
        1
    } else if inside(l.trans_btn) {
        2
    } else if inside(l.off_btn) {
        3
    } else if inside(l.sync_btn) {
        4
    } else {
        0
    }
}

fn to_d2d(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn create_text_format(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    semi_bold: bool,
) -> Option<IDWriteTextFormat> {
    let wide_fam: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    let locale: Vec<u16> = "en-us\0".encode_utf16().collect();
    let weight = if semi_bold {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    unsafe {
        dw.CreateTextFormat(
            PCWSTR(wide_fam.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )
        .ok()
    }
}

unsafe fn draw_text(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &wide,
            fmt,
            &rect,
            brush,
            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn draw_aspect_bitmap<T: std::ops::Deref<Target = ID2D1RenderTarget>>(
    rt: &T,
    bmp: &ID2D1Bitmap,
    box_x: f32,
    box_y: f32,
    box_w: f32,
    box_h: f32,
) {
    let sz = unsafe { bmp.GetSize() };
    if sz.width <= 0.0 || sz.height <= 0.0 {
        return;
    }
    let scale = (box_w / sz.width).min(box_h / sz.height);
    let dw = sz.width * scale;
    let dh = sz.height * scale;
    let dx = box_x + (box_w - dw) / 2.0;
    let dy = box_y + (box_h - dh) / 2.0;
    let dst = D2D_RECT_F {
        left: dx,
        top: dy,
        right: dx + dw,
        bottom: dy + dh,
    };
    unsafe {
        rt.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }
}

fn load_bitmap_from_memory(
    rt: &ID2D1RenderTarget,
    wic: &IWICImagingFactory,
    bytes: &[u8],
    max_dim: u32,
) -> Option<ID2D1Bitmap> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, null_mut(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut orig_w = 0u32;
        let mut orig_h = 0u32;
        frame.GetSize(&mut orig_w, &mut orig_h).ok()?;

        let converter = wic.CreateFormatConverter().ok()?;
        if max_dim > 0 && (orig_w > max_dim || orig_h > max_dim) {
            let scale = max_dim as f32 / orig_w.max(orig_h) as f32;
            let tw = ((orig_w as f32 * scale).round() as u32).max(1);
            let th = ((orig_h as f32 * scale).round() as u32).max(1);
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
                .ok()?;
            converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
        } else {
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
        }

        rt.CreateBitmapFromWicBitmap(&converter, None).ok()
    }
}

pub fn run(initial_theme: ThemeKind, initial_lang: Option<String>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let mut font_handles = Vec::new();
    for font_bytes in [FONT_NDOT, FONT_NTYPE] {
        let mut count = 0u32;
        let h = unsafe {
            AddFontMemResourceEx(
                font_bytes.as_ptr() as *const c_void,
                font_bytes.len() as u32,
                None,
                &mut count,
            )
        };
        if !h.0.is_null() {
            font_handles.push(h);
        }
    }

    let d2d_factory: ID2D1Factory =
        unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("D2D1") };
    let dwrite_factory: IDWriteFactory =
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DWrite") };
    let wic_factory: IWICImagingFactory = unsafe {
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).expect("WIC")
    };

    let hinst: HMODULE = unsafe { GetModuleHandleW(None).unwrap_or_default() };

    let ctrl_cls: Vec<u16> = format!("{CONTROLLER_CLASS_NAME}\0").encode_utf16().collect();
    let pill_cls: Vec<u16> = "CMFBudsAddonPillWnd\0".encode_utf16().collect();
    let flyout_cls: Vec<u16> = "CMFBudsAddonFlyoutWnd\0".encode_utf16().collect();

    unsafe {
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(ctrl_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(ctrl_cls.as_ptr()),
            ..Default::default()
        });
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(pill_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: PCWSTR(pill_cls.as_ptr()),
            ..Default::default()
        });
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(flyout_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(flyout_cls.as_ptr()),
            ..Default::default()
        });
    }

    let ctrl_title: Vec<u16> = "CMFBudsController\0".encode_utf16().collect();
    let pill_title: Vec<u16> = "CMF Buds Widget\0".encode_utf16().collect();
    let flyout_title: Vec<u16> = "CMF Buds Controls\0".encode_utf16().collect();

    let ctrl_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(ctrl_cls.as_ptr()),
            PCWSTR(ctrl_title.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            hinst,
            None,
        )
        .expect("ctrl window")
    };

    let pill_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            PCWSTR(pill_cls.as_ptr()),
            PCWSTR(pill_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            194,
            34,
            None,
            None,
            hinst,
            None,
        )
        .expect("pill window")
    };

    let flyout_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(flyout_cls.as_ptr()),
            PCWSTR(flyout_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            368,
            324,
            None,
            None,
            hinst,
            None,
        )
        .expect("flyout window")
    };

    let tb_msg_name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(tb_msg_name.as_ptr())) };

    let settings = AppSettings::load();
    let mut bt = BluetoothController::new(BtConfig {
        device_mac: settings.device_mac.clone(),
        poll_interval_sec: settings.poll_interval_sec,
    });
    bt.set_notify_hwnd(ctrl_hwnd);
    bt.start();

    let mut look_watcher = LookWatcher::new(initial_theme, initial_lang);
    look_watcher.set_notify_hwnd(ctrl_hwnd);
    look_watcher.start();

    let mut app = UiApp {
        bt,
        look_watcher,
        settings,
        dock_hook: None,
        ctrl_hwnd,
        pill_hwnd,
        flyout_hwnd,
        taskbar_created_msg,
        d2d_factory,
        dwrite_factory,
        wic_factory,
        pill_rt: None,
        pill_dc: HDC::default(),
        pill_dib: HBITMAP::default(),
        pill_bits: null_mut(),
        pill_dib_w: 0,
        pill_dib_h: 0,
        pill_bmp_left: None,
        pill_bmp_right: None,
        pill_bmp_case: None,
        flyout_rt: None,
        flyout_dc: HDC::default(),
        flyout_dib: HBITMAP::default(),
        flyout_dib_w: 0,
        flyout_dib_h: 0,
        flyout_bmp_left: None,
        flyout_bmp_right: None,
        flyout_bmp_case: None,
        last_placement: None,
        pill_hovered: false,
        flyout_hovered_btn: 0,
        flyout_pressed_btn: 0,
        font_handles,
    };

    app.apply_flyout_backdrop();
    app.update_pill_position_and_render();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    unsafe {
        SetTimer(ctrl_hwnd, IDT_TICK_TIMER, 1000, None);
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0).as_bool() } {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe {
        let _ = KillTimer(ctrl_hwnd, IDT_TICK_TIMER);
        if IsWindow(pill_hwnd).as_bool() {
            let _ = DestroyWindow(pill_hwnd);
        }
        if IsWindow(flyout_hwnd).as_bool() {
            let _ = DestroyWindow(flyout_hwnd);
        }
        if IsWindow(ctrl_hwnd).as_bool() {
            let _ = DestroyWindow(ctrl_hwnd);
        }
        let _ = UnregisterClassW(PCWSTR(pill_cls.as_ptr()), hinst);
        let _ = UnregisterClassW(PCWSTR(flyout_cls.as_ptr()), hinst);
        let _ = UnregisterClassW(PCWSTR(ctrl_cls.as_ptr()), hinst);
    }

    APP.with(|cell| {
        if let Some(mut app) = cell.borrow_mut().take() {
            app.cleanup();
        }
    });

    unsafe {
        CoUninitialize();
    }
}

unsafe extern "system" fn ctrl_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = APP.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(app) = borrow.as_mut() else {
            return false;
        };
        if msg == app.taskbar_created_msg || msg == WM_APP_DOCK_CHANGED {
            app.update_pill_position_and_render();
            return true;
        }
        match msg {
            WM_APP_DATA_UPDATED => {
                app.update_pill_position_and_render();
                if unsafe { IsWindowVisible(app.flyout_hwnd).as_bool() } {
                    app.render_flyout();
                }
                true
            }
            WM_APP_LOOK_UPDATED => {
                app.apply_flyout_backdrop();
                app.render_pill();
                if unsafe { IsWindowVisible(app.flyout_hwnd).as_bool() } {
                    app.render_flyout();
                }
                true
            }
            WM_APP_SHOW_FLYOUT => {
                app.update_pill_position_and_render();
                app.toggle_flyout(true);
                true
            }
            WM_APP_QUIT => {
                unsafe { PostQuitMessage(0) };
                true
            }
            WM_TIMER if wparam.0 == IDT_TICK_TIMER => {
                app.update_pill_position_and_render();
                true
            }
            _ => false,
        }
    });

    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

unsafe extern "system" fn pill_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_WINDOWPOSCHANGING => {
            let pwp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            pwp.hwndInsertAfter = HWND_TOPMOST;
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR => {
            unsafe {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cur);
                }
            }
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        if !app.pill_hovered {
                            app.pill_hovered = true;
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            unsafe {
                                let _ = TrackMouseEvent(&mut tme);
                            }
                            app.render_pill();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        if app.pill_hovered {
                            app.pill_hovered = false;
                            app.render_pill();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        app.toggle_flyout(false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        app.show_context_menu();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
            }
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        app.render_pill();
                    }
                }
            });
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
            }
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        app.render_flyout();
                    }
                }
            });
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let dpi = APP.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|a| a.effective_dpi()))
                    .unwrap_or(96)
            });
            let hit = hit_test_flyout(hwnd, dpi, pt.x as f32, pt.y as f32);
            let cur_id = if hit > 0 { IDC_HAND } else { IDC_ARROW };
            unsafe {
                if let Ok(cur) = LoadCursorW(None, cur_id) {
                    SetCursor(cur);
                }
            }
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 as i16) as f32;
            let y = ((lparam.0 >> 16) as i16) as f32;
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        let hit = hit_test_flyout(hwnd, app.effective_dpi(), x, y);
                        if hit != app.flyout_hovered_btn {
                            app.flyout_hovered_btn = hit;
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            unsafe {
                                let _ = TrackMouseEvent(&mut tme);
                            }
                            app.render_flyout();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        if app.flyout_hovered_btn != 0 {
                            app.flyout_hovered_btn = 0;
                            app.render_flyout();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 as i16) as f32;
            let y = ((lparam.0 >> 16) as i16) as f32;
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        let hit = hit_test_flyout(hwnd, app.effective_dpi(), x, y);
                        if hit > 0 {
                            app.flyout_pressed_btn = hit;
                            unsafe {
                                SetCapture(hwnd);
                            }
                            app.render_flyout();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32;
            let y = ((lparam.0 >> 16) as i16) as f32;
            unsafe {
                let _ = ReleaseCapture();
            }
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        let hit = hit_test_flyout(hwnd, app.effective_dpi(), x, y);
                        if hit > 0 && hit == app.flyout_pressed_btn {
                            match hit {
                                1 => app.bt.request_anc(AncMode::Anc),
                                2 => app.bt.request_anc(AncMode::Transparency),
                                3 => app.bt.request_anc(AncMode::Off),
                                4 => app.bt.trigger_reconnect(),
                                _ => {}
                            }
                        }
                        app.flyout_pressed_btn = 0;
                        app.render_flyout();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_SIZE => {
            return LRESULT(0);
        }
        WM_DESTROY => {
            APP.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(app) = b.as_mut() {
                        app.flyout_rt = None;
                    }
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
