use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinSock::{
    FIONBIO, INVALID_SOCKET, SD_BOTH, SO_ERROR, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_STREAM, SOCKET,
    SOCKET_ERROR, SOL_SOCKET, TIMEVAL, WSACleanup, WSADATA, WSAGetLastError, WSAStartup,
    WSAEWOULDBLOCK, WSAETIMEDOUT, closesocket, connect, getsockopt, ioctlsocket, recv, select,
    send, setsockopt, shutdown, socket, FD_SET, SOCKADDR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyW, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW};
use windows::core::PCWSTR;

pub const WM_APP_DATA_UPDATED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 101;

const AF_BTH: i32 = 32;
const BTHPROTO_RFCOMM: i32 = 3;
const RFCOMM_CHANNEL: u32 = 15;

pub const CMD_BATTERY_REQ: u16 = 0xC007;
pub const CMD_BATTERY_RESP: u16 = 0x4007;
pub const CMD_BATTERY_EVENT: u16 = 0xE001;
pub const CMD_ANC_REQ: u16 = 0xC01E;
pub const CMD_ANC_RESP: u16 = 0x401E;
pub const CMD_ANC_EVENT: u16 = 0xE003;
pub const CMD_ANC_SET: u16 = 0xF00F;

pub const CMD_LATENCY_REQ: u16 = 0xC041;
pub const CMD_LATENCY_SET: u16 = 0xF040;
pub const CMD_LATENCY_RESP: u16 = 0x4041;
pub const CMD_LATENCY_EVENT: u16 = 0x7040;

pub const CMD_IN_EAR_REQ: u16 = 0xC00E;
pub const CMD_IN_EAR_SET: u16 = 0xF004;
pub const CMD_IN_EAR_RESP: u16 = 0x400E;

pub const CMD_BASS_REQ: u16 = 0xC04E;
pub const CMD_BASS_SET: u16 = 0xF051;
pub const CMD_BASS_RESP: u16 = 0x404E;
pub const CMD_BASS_EVENT: u16 = 0x7051;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncMode {
    Anc = 1,
    Transparency = 2,
    Off = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncLevel {
    High = 1,
    Mid = 2,
    Low = 3,
    Adaptive = 4,
}

impl AncLevel {
    pub fn to_wire(self) -> u8 {
        match self {
            AncLevel::High => 0x01,
            AncLevel::Mid => 0x02,
            AncLevel::Low => 0x03,
            AncLevel::Adaptive => 0x04,
        }
    }

    pub fn from_wire(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(AncLevel::High),
            0x02 => Some(AncLevel::Mid),
            0x03 => Some(AncLevel::Low),
            0x04 => Some(AncLevel::Adaptive),
            _ => None,
        }
    }
}

impl AncMode {
    pub fn to_wire(self, level: AncLevel) -> u8 {
        match self {
            AncMode::Anc => level.to_wire(),
            AncMode::Transparency => 0x07,
            AncMode::Off => 0x05,
        }
    }

    pub fn from_wire(raw: u8) -> (Self, Option<AncLevel>) {
        match raw {
            0x05 => (AncMode::Off, None),
            0x07 => (AncMode::Transparency, None),
            0x01..=0x04 => (AncMode::Anc, AncLevel::from_wire(raw)),
            _ => (AncMode::Off, None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub mac: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct BudsState {
    pub connected: bool,
    pub has_data: bool,
    pub battery_left: Option<u8>,
    pub battery_right: Option<u8>,
    pub battery_case: Option<u8>,
    pub charging_left: bool,
    pub charging_right: bool,
    pub charging_case: bool,
    pub anc_mode: AncMode,
    pub anc_level: AncLevel,
    pub low_latency: Option<bool>,
    pub in_ear_detection: Option<bool>,
    pub ultra_bass_enabled: Option<bool>,
    pub ultra_bass_level: u8,
    pub device_name: String,
    pub device_mac: String,
}

impl Default for BudsState {
    fn default() -> Self {
        Self {
            connected: false,
            has_data: false,
            battery_left: None,
            battery_right: None,
            battery_case: None,
            charging_left: false,
            charging_right: false,
            charging_case: false,
            anc_mode: AncMode::Off,
            anc_level: AncLevel::High,
            low_latency: None,
            in_ear_detection: None,
            ultra_bass_enabled: None,
            ultra_bass_level: 3,
            device_name: "CMF Buds Pro 2".to_string(),
            device_mac: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BtConfig {
    pub device_mac: String,
    pub poll_interval_sec: u64,
}

impl Default for BtConfig {
    fn default() -> Self {
        Self {
            device_mac: "auto".to_string(),
            poll_interval_sec: 30,
        }
    }
}

pub struct BluetoothController {
    state: Arc<RwLock<BudsState>>,
    config: Arc<RwLock<BtConfig>>,
    socket: Arc<Mutex<Option<SOCKET>>>,
    stop_flag: Arc<AtomicBool>,
    wake_flag: Arc<AtomicBool>,
    force_reconnect: Arc<AtomicBool>,
    op_id: Arc<AtomicU8>,
    notify_hwnd: Arc<Mutex<isize>>,
    worker: Option<JoinHandle<()>>,
}

impl BluetoothController {
    pub fn new(config: BtConfig) -> Self {
        Self {
            state: Arc::new(RwLock::new(BudsState::default())),
            config: Arc::new(RwLock::new(config)),
            socket: Arc::new(Mutex::new(None)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            wake_flag: Arc::new(AtomicBool::new(false)),
            force_reconnect: Arc::new(AtomicBool::new(false)),
            op_id: Arc::new(AtomicU8::new(1)),
            notify_hwnd: Arc::new(Mutex::new(0)),
            worker: None,
        }
    }

    pub fn set_notify_hwnd(&self, hwnd: HWND) {
        if let Ok(mut guard) = self.notify_hwnd.lock() {
            *guard = hwnd.0 as isize;
        }
    }

    pub fn snapshot(&self) -> BudsState {
        self.state.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn trigger_sync(&self) {
        self.wake_flag.store(true, Ordering::SeqCst);
    }

    pub fn trigger_reconnect(&self) {
        self.force_reconnect.store(true, Ordering::SeqCst);
        self.wake_flag.store(true, Ordering::SeqCst);
    }

    pub fn set_initial_anc_level(&self, level: AncLevel) {
        if let Ok(mut st) = self.state.write() {
            st.anc_level = level;
        }
    }

    pub fn update_device_mac(&self, mac: String) {
        if let Ok(mut cfg) = self.config.write() {
            cfg.device_mac = mac;
        }
        self.trigger_reconnect();
    }

    pub fn request_anc(&self, mode: AncMode) {
        let level = if let Ok(mut st) = self.state.write() {
            st.anc_mode = mode;
            st.anc_level
        } else {
            AncLevel::High
        };
        notify_ui(&self.notify_hwnd);

        let payload = [0x01u8, mode.to_wire(level), 0x00];
        self.send_cmd(CMD_ANC_SET, &payload);
    }

    pub fn request_anc_level(&self, level: AncLevel) {
        if let Ok(mut st) = self.state.write() {
            st.anc_mode = AncMode::Anc;
            st.anc_level = level;
        }
        notify_ui(&self.notify_hwnd);

        let payload = [0x01u8, level.to_wire(), 0x00];
        self.send_cmd(CMD_ANC_SET, &payload);
    }

    pub fn cycle_anc(&self) {
        let next = match self.snapshot().anc_mode {
            AncMode::Anc => AncMode::Transparency,
            AncMode::Transparency => AncMode::Off,
            AncMode::Off => AncMode::Anc,
        };
        self.request_anc(next);
    }

    pub fn request_low_latency(&self, enable: bool) {
        if let Ok(mut st) = self.state.write() {
            st.low_latency = Some(enable);
        }
        notify_ui(&self.notify_hwnd);

        let payload = [if enable { 0x01u8 } else { 0x02u8 }, 0x00];
        self.send_cmd(CMD_LATENCY_SET, &payload);
    }

    pub fn request_in_ear(&self, enable: bool) {
        if let Ok(mut st) = self.state.write() {
            st.in_ear_detection = Some(enable);
        }
        notify_ui(&self.notify_hwnd);

        let payload = [0x01u8, 0x01u8, if enable { 0x01u8 } else { 0x00u8 }];
        self.send_cmd(CMD_IN_EAR_SET, &payload);
    }

    pub fn request_ultra_bass(&self, enable: bool, level: u8) {
        let lvl = level.clamp(1, 5);
        if let Ok(mut st) = self.state.write() {
            st.ultra_bass_enabled = Some(enable);
            st.ultra_bass_level = lvl;
        }
        notify_ui(&self.notify_hwnd);

        let payload = [if enable { 0x01u8 } else { 0x00u8 }, if enable { lvl * 2 } else { 0x00 }];
        self.send_cmd(CMD_BASS_SET, &payload);
    }

    fn send_cmd(&self, cmd: u16, payload: &[u8]) {
        if let Ok(guard) = self.socket.lock() {
            if let Some(sock) = *guard {
                let op = next_op_id(&self.op_id);
                let _ = send_rfcomm_packet(sock, cmd, op, payload);
            }
        }
    }

    pub fn start(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let state = Arc::clone(&self.state);
        let config = Arc::clone(&self.config);
        let socket_slot = Arc::clone(&self.socket);
        let stop_flag = Arc::clone(&self.stop_flag);
        let wake_flag = Arc::clone(&self.wake_flag);
        let force_reconnect = Arc::clone(&self.force_reconnect);
        let op_id = Arc::clone(&self.op_id);
        let notify_hwnd = Arc::clone(&self.notify_hwnd);

        self.worker = Some(thread::spawn(move || {
            worker_loop(
                state,
                config,
                socket_slot,
                stop_flag,
                wake_flag,
                force_reconnect,
                op_id,
                notify_hwnd,
            );
        }));
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(guard) = self.socket.lock() {
            if let Some(sock) = *guard {
                unsafe {
                    let _ = shutdown(sock, SD_BOTH);
                }
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BluetoothController {
    fn drop(&mut self) {
        self.stop();
    }
}

fn next_op_id(counter: &AtomicU8) -> u8 {
    let v = counter.fetch_add(1, Ordering::Relaxed);
    if v >= 250 || v == 0 {
        counter.store(1, Ordering::Relaxed);
        1
    } else {
        v
    }
}

fn notify_ui(hwnd_slot: &Arc<Mutex<isize>>) {
    if let Ok(guard) = hwnd_slot.lock() {
        let raw = *guard;
        if raw != 0 {
            let hwnd = HWND(raw as *mut c_void);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = PostMessageW(hwnd, WM_APP_DATA_UPDATED, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    state: Arc<RwLock<BudsState>>,
    config: Arc<RwLock<BtConfig>>,
    socket_slot: Arc<Mutex<Option<SOCKET>>>,
    stop_flag: Arc<AtomicBool>,
    wake_flag: Arc<AtomicBool>,
    force_reconnect: Arc<AtomicBool>,
    op_id: Arc<AtomicU8>,
    notify_hwnd: Arc<Mutex<isize>>,
) {
    let mut wsa = WSADATA::default();
    if unsafe { WSAStartup(0x0202, &mut wsa) } != 0 {
        return;
    }

    while !stop_flag.load(Ordering::SeqCst) {
        let (mac_cfg, poll_sec) = config
            .read()
            .map(|c| (c.device_mac.clone(), c.poll_interval_sec.max(5)))
            .unwrap_or_else(|_| ("auto".to_string(), 30));

        let (target_mac, friendly_name) = if mac_cfg.is_empty() || mac_cfg.eq_ignore_ascii_case("auto") {
            detect_paired_buds_mac().unwrap_or_else(|| (String::new(), "CMF Buds Pro 2".to_string()))
        } else {
            let name = list_paired_buds()
                .into_iter()
                .find(|d| d.mac.eq_ignore_ascii_case(&mac_cfg))
                .map(|d| d.name)
                .unwrap_or_else(|| "CMF Buds Pro 2".to_string());
            (mac_cfg, name)
        };

        let Some(mac_bytes) = parse_mac_string(&target_mac) else {
            sleep_interruptible(&stop_flag, &wake_flag, Duration::from_secs(4));
            continue;
        };

        let Ok(sock) = (unsafe { socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM) }) else {
            sleep_interruptible(&stop_flag, &wake_flag, Duration::from_secs(3));
            continue;
        };
        if sock == INVALID_SOCKET {
            sleep_interruptible(&stop_flag, &wake_flag, Duration::from_secs(3));
            continue;
        }

        // Non-blocking connect with 4s timeout
        let mut non_blocking: u32 = 1;
        unsafe {
            let _ = ioctlsocket(sock, FIONBIO, &mut non_blocking);
        }

        let sa = build_sockaddr_bth(mac_bytes, RFCOMM_CHANNEL);
        let rc = unsafe { connect(sock, sa.as_ptr() as *const SOCKADDR, sa.len() as i32) };
        let mut connected = rc == 0;
        if !connected {
            let err = unsafe { WSAGetLastError() };
            if err == WSAEWOULDBLOCK {
                let mut write_set = FD_SET::default();
                write_set.fd_count = 1;
                write_set.fd_array[0] = sock;
                let tv = TIMEVAL {
                    tv_sec: 8,
                    tv_usec: 0,
                };
                let sel = unsafe { select(0, None, Some(&mut write_set), None, Some(&tv)) };
                if sel > 0 {
                    let mut opt_err: i32 = 0;
                    let mut opt_len: i32 = std::mem::size_of::<i32>() as i32;
                    let ok = unsafe {
                        getsockopt(
                            sock,
                            SOL_SOCKET,
                            SO_ERROR,
                            windows::core::PSTR(&mut opt_err as *mut i32 as *mut u8),
                            &mut opt_len,
                        )
                    };
                    if ok == 0 && opt_err == 0 {
                        connected = true;
                    }
                }
            }
        }

        if !connected {
            unsafe {
                let _ = closesocket(sock);
            }
            if let Ok(mut st) = state.write() {
                if st.connected {
                    st.connected = false;
                }
            }
            notify_ui(&notify_hwnd);
            sleep_interruptible(&stop_flag, &wake_flag, Duration::from_millis(3500));
            continue;
        }

        // Switch back to blocking with 1500ms timeouts
        non_blocking = 0;
        unsafe {
            let _ = ioctlsocket(sock, FIONBIO, &mut non_blocking);
            let timeout_ms: i32 = 1500;
            let bytes = timeout_ms.to_ne_bytes();
            let _ = setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, Some(&bytes));
            let _ = setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, Some(&bytes));
        }

        if let Ok(mut guard) = socket_slot.lock() {
            *guard = Some(sock);
        }
        if let Ok(mut st) = state.write() {
            st.connected = true;
            st.device_mac = target_mac.clone();
            st.device_name = friendly_name.clone();
        }
        notify_ui(&notify_hwnd);

        let _ = send_rfcomm_packet(sock, CMD_BATTERY_REQ, next_op_id(&op_id), &[]);
        thread::sleep(Duration::from_millis(60));
        let _ = send_rfcomm_packet(sock, CMD_ANC_REQ, next_op_id(&op_id), &[]);
        thread::sleep(Duration::from_millis(40));
        let _ = send_rfcomm_packet(sock, CMD_LATENCY_REQ, next_op_id(&op_id), &[]);
        thread::sleep(Duration::from_millis(40));
        let _ = send_rfcomm_packet(sock, CMD_IN_EAR_REQ, next_op_id(&op_id), &[]);
        thread::sleep(Duration::from_millis(40));
        let _ = send_rfcomm_packet(sock, CMD_BASS_REQ, next_op_id(&op_id), &[]);

        let mut rx_buf: Vec<u8> = Vec::with_capacity(512);
        let mut temp_buf = [0u8; 1024];
        let mut last_poll = Instant::now();

        while !stop_flag.load(Ordering::SeqCst) {
            if force_reconnect.swap(false, Ordering::SeqCst) {
                break;
            }
            if wake_flag.swap(false, Ordering::SeqCst) {
                if !send_rfcomm_packet(sock, CMD_BATTERY_REQ, next_op_id(&op_id), &[]) {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
                let _ = send_rfcomm_packet(sock, CMD_ANC_REQ, next_op_id(&op_id), &[]);
                thread::sleep(Duration::from_millis(35));
                let _ = send_rfcomm_packet(sock, CMD_LATENCY_REQ, next_op_id(&op_id), &[]);
                thread::sleep(Duration::from_millis(35));
                let _ = send_rfcomm_packet(sock, CMD_IN_EAR_REQ, next_op_id(&op_id), &[]);
                thread::sleep(Duration::from_millis(35));
                let _ = send_rfcomm_packet(sock, CMD_BASS_REQ, next_op_id(&op_id), &[]);
                last_poll = Instant::now();
            }

            if last_poll.elapsed() >= Duration::from_secs(poll_sec) {
                if !send_rfcomm_packet(sock, CMD_BATTERY_REQ, next_op_id(&op_id), &[]) {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
                let _ = send_rfcomm_packet(sock, CMD_ANC_REQ, next_op_id(&op_id), &[]);
                last_poll = Instant::now();
            }

            let n = unsafe { recv(sock, &mut temp_buf, Default::default()) };
            if n > 0 {
                rx_buf.extend_from_slice(&temp_buf[..n as usize]);
                while rx_buf.len() >= 10 {
                    if rx_buf[0] != 0x55 {
                        rx_buf.remove(0);
                        continue;
                    }
                    let payload_len = rx_buf[5] as usize;
                    let frame_len = 8 + payload_len + 2;
                    if rx_buf.len() < frame_len {
                        break;
                    }
                    let cmd = u16::from_le_bytes([rx_buf[3], rx_buf[4]]);
                    let payload = &rx_buf[8..8 + payload_len];
                    let mut updated = false;

                    if cmd == CMD_BATTERY_RESP || cmd == CMD_BATTERY_EVENT {
                        let parsed = parse_battery_frame(payload);
                        if let Ok(mut st) = state.write() {
                            if let Some((lvl, chg)) = parsed.left {
                                st.battery_left = Some(lvl);
                                st.charging_left = chg;
                            }
                            if let Some((lvl, chg)) = parsed.right {
                                st.battery_right = Some(lvl);
                                st.charging_right = chg;
                            }
                            if let Some((lvl, chg)) = parsed.case {
                                st.battery_case = Some(lvl);
                                st.charging_case = chg;
                            }
                            st.has_data = st.battery_left.is_some() || st.battery_right.is_some();
                            updated = true;
                        }
                    } else if cmd == CMD_ANC_RESP || cmd == CMD_ANC_EVENT {
                        if let Some((mode, maybe_lvl)) = parse_anc_frame(cmd, payload) {
                            if let Ok(mut st) = state.write() {
                                st.anc_mode = mode;
                                if let Some(lvl) = maybe_lvl {
                                    st.anc_level = lvl;
                                }
                                updated = true;
                            }
                        }
                    } else if cmd == CMD_LATENCY_RESP || cmd == CMD_LATENCY_EVENT {
                        if let Some(enabled) = parse_latency_frame(cmd, payload) {
                            if let Ok(mut st) = state.write() {
                                st.low_latency = Some(enabled);
                                updated = true;
                            }
                        }
                    } else if cmd == CMD_IN_EAR_RESP {
                        if let Some(enabled) = parse_in_ear_frame(payload) {
                            if let Ok(mut st) = state.write() {
                                st.in_ear_detection = Some(enabled);
                                updated = true;
                            }
                        }
                    } else if cmd == CMD_BASS_RESP || cmd == CMD_BASS_EVENT {
                        if let Some((enabled, lvl)) = parse_bass_frame(payload) {
                            if let Ok(mut st) = state.write() {
                                st.ultra_bass_enabled = Some(enabled);
                                if lvl >= 1 {
                                    st.ultra_bass_level = lvl.clamp(1, 5);
                                }
                                updated = true;
                            }
                        }
                    }

                    if updated {
                        notify_ui(&notify_hwnd);
                    }
                    rx_buf.drain(..frame_len);
                }
            } else if n == 0 {
                break;
            } else if n == SOCKET_ERROR {
                let err = unsafe { WSAGetLastError() };
                if err != WSAETIMEDOUT && err != WSAEWOULDBLOCK {
                    break;
                }
            }
        }

        if let Ok(mut guard) = socket_slot.lock() {
            *guard = None;
        }
        unsafe {
            let _ = closesocket(sock);
        }
        if let Ok(mut st) = state.write() {
            st.connected = false;
        }
        notify_ui(&notify_hwnd);
        sleep_interruptible(&stop_flag, &wake_flag, Duration::from_secs(3));
    }

    unsafe {
        let _ = WSACleanup();
    }
}

fn sleep_interruptible(stop: &AtomicBool, wake: &AtomicBool, total: Duration) {
    let start = Instant::now();
    while start.elapsed() < total {
        if stop.load(Ordering::SeqCst) || wake.swap(false, Ordering::SeqCst) {
            return;
        }
        thread::sleep(Duration::from_millis(80));
    }
}

fn build_sockaddr_bth(mac: [u8; 6], channel: u32) -> [u8; 30] {
    let mut sa = [0u8; 30];
    sa[0] = AF_BTH as u8;
    sa[1] = 0;
    for i in 0..6 {
        sa[2 + i] = mac[5 - i];
    }
    sa[26..30].copy_from_slice(&channel.to_le_bytes());
    sa
}

pub fn calculate_modbus_crc(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= byte as u16;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn build_packet(command: u16, op_id: u8, payload: &[u8]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8 + payload.len() + 2);
    pkt.push(0x55);
    pkt.push(0x60);
    pkt.push(0x01);
    pkt.extend_from_slice(&command.to_le_bytes());
    pkt.push(payload.len() as u8);
    pkt.push(0x00);
    pkt.push(op_id);
    pkt.extend_from_slice(payload);
    let crc = calculate_modbus_crc(&pkt);
    pkt.extend_from_slice(&crc.to_le_bytes());
    pkt
}

fn send_rfcomm_packet(sock: SOCKET, command: u16, op_id: u8, payload: &[u8]) -> bool {
    let pkt = build_packet(command, op_id, payload);
    let sent = unsafe { send(sock, &pkt, Default::default()) };
    sent == pkt.len() as i32
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedBattery {
    pub left: Option<(u8, bool)>,
    pub right: Option<(u8, bool)>,
    pub case: Option<(u8, bool)>,
}

pub fn parse_battery_frame(payload: &[u8]) -> ParsedBattery {
    let mut out = ParsedBattery::default();
    if payload.is_empty() {
        return out;
    }
    let count = payload[0] as usize;
    for i in 0..count {
        let off = 1 + i * 2;
        if off + 1 >= payload.len() {
            break;
        }
        let id = payload[off];
        let raw = payload[off + 1];
        let level = (raw & 0x7F).min(100);
        let charging = (raw & 0x80) != 0;
        match id {
            0x02 => out.left = Some((level, charging)),
            0x03 => out.right = Some((level, charging)),
            0x04 => out.case = Some((level, charging)),
            _ => {}
        }
    }
    out
}

pub fn parse_anc_frame(cmd: u16, payload: &[u8]) -> Option<(AncMode, Option<AncLevel>)> {
    if payload.is_empty() {
        return None;
    }
    let raw = if cmd == CMD_ANC_RESP {
        if payload.len() >= 5 {
            payload[4]
        } else if payload.len() >= 2 {
            payload[1]
        } else {
            payload[0]
        }
    } else if payload.len() >= 2 {
        payload[1]
    } else {
        payload[0]
    };
    Some(AncMode::from_wire(raw))
}

pub fn parse_latency_frame(cmd: u16, payload: &[u8]) -> Option<bool> {
    if payload.is_empty() {
        return None;
    }
    let raw = if cmd == CMD_LATENCY_EVENT && payload.len() >= 2 && payload[0] == 0x01 && (payload[1] == 0x01 || payload[1] == 0x02) {
        payload[1]
    } else {
        payload[0]
    };
    match raw {
        0x01 => Some(true),
        0x00 | 0x02 => Some(false),
        _ => None,
    }
}

pub fn parse_in_ear_frame(payload: &[u8]) -> Option<bool> {
    if payload.len() >= 3 {
        Some(payload[2] == 0x01)
    } else if !payload.is_empty() {
        Some(payload[0] == 0x01)
    } else {
        None
    }
}

pub fn parse_bass_frame(payload: &[u8]) -> Option<(bool, u8)> {
    if payload.len() < 2 {
        return None;
    }
    let enabled = payload[0] == 0x01;
    let level = (payload[1] / 2).clamp(1, 5);
    Some((enabled, level))
}

pub fn parse_mac_string(mac_str: &str) -> Option<[u8; 6]> {
    let clean: String = mac_str
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if clean.len() != 12 {
        return None;
    }
    let mut out = [0u8; 6];
    for i in 0..6 {
        out[i] = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn list_paired_buds() -> Vec<PairedDevice> {
    let subkey: Vec<u16> = "SYSTEM\\CurrentControlSet\\Services\\BTHPORT\\Parameters\\Devices\0"
        .encode_utf16()
        .collect();
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    } != ERROR_SUCCESS
    {
        return Vec::new();
    }

    let mut index = 0u32;
    let mut name_buf = [0u16; 256];
    let mut devices = Vec::new();
    let val_name: Vec<u16> = "Name\0".encode_utf16().collect();

    loop {
        if unsafe { RegEnumKeyW(hkey, index, Some(&mut name_buf)) } != ERROR_SUCCESS {
            break;
        }
        index += 1;

        let len = name_buf.iter().position(|&c| c == 0).unwrap_or(name_buf.len());
        let raw_mac = String::from_utf16_lossy(&name_buf[..len]);

        let mut dev_key = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                hkey,
                PCWSTR(name_buf.as_ptr()),
                0,
                KEY_READ,
                &mut dev_key,
            )
        } == ERROR_SUCCESS
        {
            let mut data = [0u8; 256];
            let mut data_len = data.len() as u32;
            let mut reg_type = REG_VALUE_TYPE(0);
            if unsafe {
                RegQueryValueExW(
                    dev_key,
                    PCWSTR(val_name.as_ptr()),
                    None,
                    Some(&mut reg_type),
                    Some(data.as_mut_ptr()),
                    Some(&mut data_len),
                )
            } == ERROR_SUCCESS
            {
                let nul_end = data[..data_len as usize]
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(data_len as usize);
                let friendly = String::from_utf8_lossy(&data[..nul_end]).trim().to_string();
                let lower = friendly.to_ascii_lowercase();
                if (lower.contains("buds pro 2")
                    || lower.contains("cmf buds")
                    || lower.contains("nothing")
                    || lower.contains("ear (")
                    || lower.contains("ear stick"))
                    && raw_mac.len() == 12
                {
                    let formatted = format!(
                        "{}:{}:{}:{}:{}:{}",
                        &raw_mac[0..2].to_ascii_uppercase(),
                        &raw_mac[2..4].to_ascii_uppercase(),
                        &raw_mac[4..6].to_ascii_uppercase(),
                        &raw_mac[6..8].to_ascii_uppercase(),
                        &raw_mac[8..10].to_ascii_uppercase(),
                        &raw_mac[10..12].to_ascii_uppercase(),
                    );
                    devices.push(PairedDevice {
                        mac: formatted,
                        name: friendly,
                    });
                }
            }
            unsafe {
                let _ = RegCloseKey(dev_key);
            }
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    devices
}

pub fn detect_paired_buds_mac() -> Option<(String, String)> {
    list_paired_buds()
        .into_iter()
        .next()
        .map(|d| (d.mac, d.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_parsing_works() {
        assert_eq!(
            parse_mac_string("2C:BE:EE:C1:D9:2B"),
            Some([0x2C, 0xBE, 0xEE, 0xC1, 0xD9, 0x2B])
        );
        assert_eq!(
            parse_mac_string("2cbe-eec1-d92b"),
            Some([0x2C, 0xBE, 0xEE, 0xC1, 0xD9, 0x2B])
        );
        assert_eq!(parse_mac_string("invalid"), None);
    }

    #[test]
    fn battery_frame_parsing() {
        // 3 entries: Left 85% charging, Right 90% not charging, Case 60% charging
        let payload = [3, 0x02, 85 | 0x80, 0x03, 90, 0x04, 60 | 0x80];
        let parsed = parse_battery_frame(&payload);
        assert_eq!(parsed.left, Some((85, true)));
        assert_eq!(parsed.right, Some((90, false)));
        assert_eq!(parsed.case, Some((60, true)));
    }

    #[test]
    fn anc_frame_parsing() {
        assert_eq!(
            parse_anc_frame(CMD_ANC_RESP, &[0x02, 0x01, 0x00, 0x01, 0x07, 0x00]),
            Some((AncMode::Transparency, None))
        );
        assert_eq!(
            parse_anc_frame(CMD_ANC_EVENT, &[0x01, 0x01, 0x00]),
            Some((AncMode::Anc, Some(AncLevel::High)))
        );
        assert_eq!(
            parse_anc_frame(CMD_ANC_EVENT, &[0x01, 0x04, 0x00]),
            Some((AncMode::Anc, Some(AncLevel::Adaptive)))
        );
        assert_eq!(
            parse_anc_frame(CMD_ANC_EVENT, &[0x01, 0x05, 0x00]),
            Some((AncMode::Off, None))
        );
    }

    #[test]
    fn extra_modes_frame_parsing() {
        assert_eq!(parse_latency_frame(CMD_LATENCY_RESP, &[0x01]), Some(true));
        assert_eq!(parse_latency_frame(CMD_LATENCY_RESP, &[0x02]), Some(false));
        assert_eq!(parse_in_ear_frame(&[0x01, 0x01, 0x01]), Some(true));
        assert_eq!(parse_in_ear_frame(&[0x01, 0x01, 0x00]), Some(false));
        assert_eq!(parse_bass_frame(&[0x01, 6]), Some((true, 3)));
        assert_eq!(parse_bass_frame(&[0x00, 0]), Some((false, 1)));
    }

    #[test]
    fn packet_crc_is_stable() {
        let pkt = build_packet(CMD_BATTERY_REQ, 1, &[]);
        assert_eq!(pkt.len(), 10);
        assert_eq!(&pkt[0..5], &[0x55, 0x60, 0x01, 0x07, 0xC0]);
        let crc = calculate_modbus_crc(&pkt[..8]);
        assert_eq!(&pkt[8..10], &crc.to_le_bytes());
    }

    #[test]
    #[ignore]
    fn live_probe() {
        let found = detect_paired_buds_mac();
        println!("detect_paired_buds_mac = {:?}", found);
        let (mac, name) = found.expect("no buds in registry");
        let mac_bytes = parse_mac_string(&mac).expect("bad mac");
        println!("MAC={} name={} bytes={:02X?}", mac, name, mac_bytes);

        let mut wsa = WSADATA::default();
        let wsa_rc = unsafe { WSAStartup(0x0202, &mut wsa) };
        println!("WSAStartup = {}", wsa_rc);

        let sock = unsafe { socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM) };
        println!("socket = {:?}", sock);
        let sock = sock.expect("socket failed");

        let sa = build_sockaddr_bth(mac_bytes, RFCOMM_CHANNEL);
        println!("sa = {:02X?}", sa);

        let rc = unsafe { connect(sock, sa.as_ptr() as *const SOCKADDR, sa.len() as i32) };
        let err = unsafe { WSAGetLastError() };
        println!("blocking connect rc={} err={:?}", rc, err);

        if rc == 0 {
            let timeout_ms: i32 = 2000;
            let bytes = timeout_ms.to_ne_bytes();
            unsafe {
                let _ = setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, Some(&bytes));
                let _ = setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, Some(&bytes));
            }
            let sent = send_rfcomm_packet(sock, CMD_BATTERY_REQ, 1, &[]);
            println!("sent battery req = {}", sent);
            let mut buf = [0u8; 256];
            let n = unsafe { recv(sock, &mut buf, Default::default()) };
            println!("recv n={} bytes={:02X?}", n, &buf[..n.max(0) as usize]);
        }
        unsafe {
            let _ = closesocket(sock);
            let _ = WSACleanup();
        }
    }
}
