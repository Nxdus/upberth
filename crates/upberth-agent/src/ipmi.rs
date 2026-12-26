//! Native Linux `/dev/ipmi0` interface for BMC fan discovery (SDR + Get Sensor Reading)
//! and Dell PowerEdge iDRAC OEM manual/auto fan speed control (`NetFn 0x30, Cmd 0x30`).
//!
//! Pure-Rust ioctl implementation against Linux's `ipmi_devintf` kernel driver — no
//! external `ipmitool` binary required.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// Parsed metadata for a numeric IPMI fan sensor (SDR Type 01h, Sensor Type 0x04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpmiFanSdr {
    pub sensor_num: u8,
    pub owner_lun: u8,
    pub label: String,
    pub analog_fmt: u8,
    pub linearization: u8,
    pub m: i16,
    pub b: i16,
    pub r_exp: i8,
    pub b_exp: i8,
}

/// Sign-extend an unsigned `bits`-wide two's complement integer to `i16`.
#[inline]
pub fn sign_extend_i16(val: u16, bits: u8) -> i16 {
    let shift = 16 - bits;
    ((val << shift) as i16) >> shift
}

/// Sign-extend an unsigned `bits`-wide two's complement integer to `i8`.
#[inline]
pub fn sign_extend_i8(val: u8, bits: u8) -> i8 {
    let shift = 8 - bits;
    ((val << shift) as i8) >> shift
}

/// Decode an IPMI SDR Type/Length encoded ID string (IPMI v2.0 Section 43.15).
pub fn decode_sdr_id_string(type_len: u8, bytes: &[u8]) -> String {
    let len = (type_len & 0x1F) as usize;
    let slice = &bytes[..len.min(bytes.len())];
    let encoding = (type_len >> 6) & 0x03;

    match encoding {
        // 11b: 8-bit ASCII + Latin-1
        0x03 => String::from_utf8_lossy(slice).trim().to_string(),
        // 10b: 6-bit packed ASCII (4 chars per 3 bytes, each + 0x20)
        0x02 => {
            let mut out = String::new();
            let mut i = 0;
            while i < slice.len() {
                let b0 = slice[i] as u32;
                let b1 = slice.get(i + 1).copied().unwrap_or(0) as u32;
                let b2 = slice.get(i + 2).copied().unwrap_or(0) as u32;
                let packed = b0 | (b1 << 8) | (b2 << 16);
                let chars = [
                    ((packed & 0x3F) as u8) + 0x20,
                    (((packed >> 6) & 0x3F) as u8) + 0x20,
                    (((packed >> 12) & 0x3F) as u8) + 0x20,
                    (((packed >> 18) & 0x3F) as u8) + 0x20,
                ];
                let count = match slice.len() - i {
                    1 => 1,
                    2 => 2,
                    _ => 4,
                };
                for c in chars.into_iter().take(count) {
                    out.push(c as char);
                }
                i += 3;
            }
            out.trim().to_string()
        }
        // 01b: BCD+
        0x01 => {
            const TABLE: [char; 16] = [
                '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', ' ', '-', '.', ':', ',', '_',
            ];
            let mut out = String::with_capacity(slice.len() * 2);
            for &b in slice {
                out.push(TABLE[((b >> 4) & 0x0F) as usize]);
                out.push(TABLE[(b & 0x0F) as usize]);
            }
            out.trim().to_string()
        }
        // 00b: Unicode (fallback to ASCII lossy)
        _ => String::from_utf8_lossy(slice).trim().to_string(),
    }
}

/// Parse an IPMI SDR Full Sensor Record (Type 01h) body (bytes AFTER the 5-byte SDR header)
/// and return `Some(IpmiFanSdr)` if it represents a numeric/threshold Fan sensor (Sensor Type `0x04`).
///
/// Offsets follow IPMI v2.0 Table 43-1 (`body[0]` = Record Byte 6 = Sensor Owner ID).
pub fn parse_full_fan_sdr_body(body: &[u8]) -> Option<IpmiFanSdr> {
    // Full Sensor Record body requires at least 43 bytes through ID String Type/Length (byte 48).
    if body.len() < 43 {
        return None;
    }

    let owner_lun = body[1] & 0x03;
    let sensor_num = body[2];
    let sensor_type = body[7]; // Byte 13: 0x04 = Fan
    let event_reading_type = body[8]; // Byte 14: 0x01 = Threshold

    // Only accept numeric threshold Fan sensors (skip discrete fan redundancy/presence sensors).
    if sensor_type != 0x04 || event_reading_type != 0x01 {
        return None;
    }

    let unit1 = body[15]; // Byte 21
    let analog_fmt = (unit1 >> 6) & 0x03;
    if analog_fmt == 0x03 {
        // 11b = does not return analog (numeric) reading
        return None;
    }

    let linearization = body[18] & 0x7F; // Byte 24
    let m_ls = body[19] as u16; // Byte 25
    let m_ms_tol = body[20] as u16; // Byte 26
    let b_ls = body[21] as u16; // Byte 27
    let b_ms_acc = body[22] as u16; // Byte 28
    let r_b_exp = body[24]; // Byte 30

    let m = sign_extend_i16(m_ls | ((m_ms_tol & 0xC0) << 2), 10);
    let b = sign_extend_i16(b_ls | ((b_ms_acc & 0xC0) << 2), 10);
    let r_exp = sign_extend_i8((r_b_exp >> 4) & 0x0F, 4);
    let b_exp = sign_extend_i8(r_b_exp & 0x0F, 4);

    let id_type_len = body[42]; // Byte 48
    let raw_label = decode_sdr_id_string(id_type_len, &body[43..]);
    let label = if raw_label.is_empty() {
        format!("IPMI Fan {sensor_num}")
    } else {
        raw_label
    };

    Some(IpmiFanSdr {
        sensor_num,
        owner_lun,
        label,
        analog_fmt,
        linearization,
        m,
        b,
        r_exp,
        b_exp,
    })
}

/// Convert a raw 8-bit IPMI sensor reading to RPM using the SDR linear conversion formula:
/// `y = (M * x + B * 10^B_exp) * 10^R_exp`.
pub fn convert_raw_rpm(sdr: &IpmiFanSdr, raw: u8) -> Option<u32> {
    let x: f64 = match sdr.analog_fmt {
        0x00 => raw as f64,
        0x01 => {
            // 1's complement signed 8-bit
            if raw & 0x80 != 0 {
                -(((raw ^ 0xFF) as i32) as f64)
            } else {
                raw as f64
            }
        }
        0x02 => (raw as i8) as f64,
        _ => return None,
    };

    let y = ((sdr.m as f64) * x + (sdr.b as f64) * 10f64.powi(sdr.b_exp as i32))
        * 10f64.powi(sdr.r_exp as i32);

    let val = match sdr.linearization {
        0x00 => y,
        0x01 if y > 0.0 => y.ln(),
        0x02 if y > 0.0 => y.log10(),
        0x03 if y > 0.0 => y.log2(),
        0x04 => y.exp(),
        0x05 => 10f64.powf(y),
        0x06 => 2f64.powf(y),
        0x07 if y != 0.0 => 1.0 / y,
        0x08 => y * y,
        0x09 => y * y * y,
        0x0A if y >= 0.0 => y.sqrt(),
        0x0B => y.cbrt(),
        _ => y,
    };

    if !val.is_finite() || val < 0.0 {
        return None;
    }
    Some(val.round() as u32)
}

/// Check DMI strings to see if this host is a Dell PowerEdge server supporting iDRAC OEM fan control.
pub fn is_dell_poweredge_dmi(sys_vendor: &str, product_name: &str) -> bool {
    let vendor_lc = sys_vendor.trim().to_ascii_lowercase();
    let product_lc = product_name.trim().to_ascii_lowercase();
    vendor_lc.contains("dell") && product_lc.contains("poweredge")
}

/// Dell IANA Enterprise Number (674 = `0x0002A2`) returned in IPMI `Get Device ID` bytes 7..10.
pub const DELL_IANA_ENTERPRISE_ID: u32 = 674;

#[cfg(target_os = "linux")]
pub mod linux {
    use std::{
        fs::{self, File, OpenOptions},
        os::unix::io::AsRawFd,
        path::Path,
        sync::{Mutex, OnceLock},
    };

    use tracing::{debug, info, warn};
    use upberth_protocol::{FanControlMode, FanSensor};

    use super::{
        convert_raw_rpm, is_dell_poweredge_dmi, parse_full_fan_sdr_body, IpmiFanSdr,
        DELL_IANA_ENTERPRISE_ID,
    };

    pub const DELL_ALL_FANS_ID: &str = "ipmi:dell:all";

    const IPMI_MAX_ADDR_SIZE: usize = 32;
    const IPMI_SYSTEM_INTERFACE_ADDR_TYPE: libc::c_int = 0x0c;
    const IPMI_BMC_CHANNEL: libc::c_short = 0x0f;
    const IPMI_RESPONSE_RECV_TYPE: libc::c_int = 1;
    const IPMI_IOC_MAGIC: u32 = b'i' as u32;

    const IPMI_NETFN_SENSOR_EVENT: u8 = 0x04;
    const IPMI_NETFN_APP: u8 = 0x06;
    const IPMI_NETFN_STORAGE: u8 = 0x0A;
    const IPMI_NETFN_DELL_OEM: u8 = 0x30;

    const IPMI_CMD_GET_DEVICE_ID: u8 = 0x01;
    const IPMI_CMD_RESERVE_SDR_REPO: u8 = 0x22;
    const IPMI_CMD_GET_SDR: u8 = 0x23;
    const IPMI_CMD_GET_SENSOR_READING: u8 = 0x2D;
    const IPMI_CMD_DELL_FAN_CONTROL: u8 = 0x30;

    const IPMI_SDR_TYPE_FULL_SENSOR: u8 = 0x01;
    const IPMI_CC_OK: u8 = 0x00;
    const IPMI_CC_RESERVATION_CANCELED: u8 = 0xC5;

    const SDR_CHUNK_SIZE: u8 = 16;
    const MAX_SDR_RECORDS: usize = 512;
    const IPMI_POLL_TIMEOUT_MS: libc::c_int = 1500;

    #[repr(C)]
    struct IpmiAddr {
        addr_type: libc::c_int,
        channel: libc::c_short,
        data: [u8; IPMI_MAX_ADDR_SIZE],
    }

    #[repr(C)]
    struct IpmiSystemInterfaceAddr {
        addr_type: libc::c_int,
        channel: libc::c_short,
        lun: libc::c_uchar,
    }

    #[repr(C)]
    struct IpmiMsg {
        netfn: libc::c_uchar,
        cmd: libc::c_uchar,
        data_len: libc::c_ushort,
        data: *mut libc::c_uchar,
    }

    #[repr(C)]
    struct IpmiReq {
        addr: *mut libc::c_uchar,
        addr_len: libc::c_uint,
        msgid: libc::c_long,
        msg: IpmiMsg,
    }

    #[repr(C)]
    struct IpmiRecv {
        recv_type: libc::c_int,
        addr: *mut libc::c_uchar,
        addr_len: libc::c_uint,
        msgid: libc::c_long,
        msg: IpmiMsg,
    }

    const IOC_NONE: u32 = 0;
    const IOC_WRITE: u32 = 1;
    const IOC_READ: u32 = 2;

    const fn ioc(dir: u32, ty: u32, nr: u32, size: usize) -> libc::Ioctl {
        ((dir << 30) | ((size as u32) << 16) | (ty << 8) | nr) as libc::Ioctl
    }

    const fn ior<T>(ty: u32, nr: u32) -> libc::Ioctl {
        ioc(IOC_READ, ty, nr, std::mem::size_of::<T>())
    }

    const fn iowr<T>(ty: u32, nr: u32) -> libc::Ioctl {
        ioc(IOC_READ | IOC_WRITE, ty, nr, std::mem::size_of::<T>())
    }

    const IPMICTL_RECEIVE_MSG_TRUNC: libc::Ioctl = iowr::<IpmiRecv>(IPMI_IOC_MAGIC, 11);
    const IPMICTL_SEND_COMMAND: libc::Ioctl = ior::<IpmiReq>(IPMI_IOC_MAGIC, 13);
    const IPMICTL_SET_GETS_EVENTS_CMD: libc::Ioctl = ior::<libc::c_int>(IPMI_IOC_MAGIC, 16);

    #[allow(dead_code)]
    const _IOC_NONE_UNUSED: u32 = IOC_NONE;

    struct IpmiDevice {
        file: File,
        next_msgid: libc::c_long,
    }

    impl IpmiDevice {
        fn open() -> Result<Self, String> {
            let candidates = ["/dev/ipmi0", "/dev/ipmi/0", "/dev/ipmidev/0"];
            let mut last_err = String::from("No /dev/ipmi0 device found");
            for path in candidates {
                if !Path::new(path).exists() {
                    continue;
                }
                match OpenOptions::new().read(true).write(true).open(path) {
                    Ok(file) => {
                        let mut gets_events: libc::c_int = 0;
                        // Disable async event queuing on this fd (best-effort).
                        let _ = unsafe {
                            libc::ioctl(
                                file.as_raw_fd(),
                                IPMICTL_SET_GETS_EVENTS_CMD,
                                &mut gets_events as *mut libc::c_int,
                            )
                        };
                        return Ok(Self {
                            file,
                            next_msgid: 1,
                        });
                    }
                    Err(e) => {
                        last_err = format!("Failed opening {path}: {e}");
                    }
                }
            }
            Err(last_err)
        }

        /// Send an IPMI request to the local BMC and return `(completion_code, response_payload)`.
        fn command(&mut self, netfn: u8, lun: u8, cmd: u8, data: &[u8]) -> Result<(u8, Vec<u8>), String> {
            let msgid = self.next_msgid;
            self.next_msgid = self.next_msgid.wrapping_add(1).max(1);

            let mut addr = IpmiSystemInterfaceAddr {
                addr_type: IPMI_SYSTEM_INTERFACE_ADDR_TYPE,
                channel: IPMI_BMC_CHANNEL,
                lun,
            };

            let mut tx_buf = data.to_vec();
            let req = IpmiReq {
                addr: (&mut addr as *mut IpmiSystemInterfaceAddr).cast::<libc::c_uchar>(),
                addr_len: std::mem::size_of::<IpmiSystemInterfaceAddr>() as libc::c_uint,
                msgid,
                msg: IpmiMsg {
                    netfn,
                    cmd,
                    data_len: tx_buf.len() as libc::c_ushort,
                    data: if tx_buf.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        tx_buf.as_mut_ptr()
                    },
                },
            };

            let fd = self.file.as_raw_fd();
            let send_rc = unsafe { libc::ioctl(fd, IPMICTL_SEND_COMMAND, &req as *const IpmiReq) };
            if send_rc < 0 {
                return Err(format!(
                    "IPMICTL_SEND_COMMAND (netfn=0x{netfn:02x}, cmd=0x{cmd:02x}) failed: {}",
                    std::io::Error::last_os_error()
                ));
            }

            let mut rx_addr = IpmiAddr {
                addr_type: 0,
                channel: 0,
                data: [0u8; IPMI_MAX_ADDR_SIZE],
            };
            let mut rx_buf = [0u8; 256];

            // Loop to skip any stale responses or async events until we match our `msgid`.
            for _ in 0..8 {
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let poll_rc = unsafe { libc::poll(&mut pfd as *mut libc::pollfd, 1, IPMI_POLL_TIMEOUT_MS) };
                if poll_rc == 0 {
                    return Err(format!(
                        "Timed out waiting for BMC response (netfn=0x{netfn:02x}, cmd=0x{cmd:02x})"
                    ));
                }
                if poll_rc < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(format!("poll(/dev/ipmi0) failed: {err}"));
                }

                let mut recv = IpmiRecv {
                    recv_type: 0,
                    addr: (&mut rx_addr as *mut IpmiAddr).cast::<libc::c_uchar>(),
                    addr_len: std::mem::size_of::<IpmiAddr>() as libc::c_uint,
                    msgid: 0,
                    msg: IpmiMsg {
                        netfn: 0,
                        cmd: 0,
                        data_len: rx_buf.len() as libc::c_ushort,
                        data: rx_buf.as_mut_ptr(),
                    },
                };

                let recv_rc =
                    unsafe { libc::ioctl(fd, IPMICTL_RECEIVE_MSG_TRUNC, &mut recv as *mut IpmiRecv) };
                if recv_rc < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        || err.kind() == std::io::ErrorKind::Interrupted
                    {
                        continue;
                    }
                    return Err(format!("IPMICTL_RECEIVE_MSG_TRUNC failed: {err}"));
                }

                if recv.recv_type == IPMI_RESPONSE_RECV_TYPE && recv.msgid == msgid {
                    let len = (recv.msg.data_len as usize).min(rx_buf.len());
                    if len == 0 {
                        return Err("Empty IPMI response from BMC".to_string());
                    }
                    let cc = rx_buf[0];
                    return Ok((cc, rx_buf[1..len].to_vec()));
                }
            }

            Err(format!(
                "Did not receive matching BMC response for msgid={msgid} (netfn=0x{netfn:02x}, cmd=0x{cmd:02x})"
            ))
        }

        fn get_manufacturer_id(&mut self) -> Option<u32> {
            let (cc, payload) = self
                .command(IPMI_NETFN_APP, 0, IPMI_CMD_GET_DEVICE_ID, &[])
                .ok()?;
            if cc != IPMI_CC_OK || payload.len() < 9 {
                return None;
            }
            // IPMI Get Device ID response bytes (after CC):
            // 0=dev_id, 1=dev_rev, 2=fw_rev1, 3=fw_rev2, 4=ipmi_ver, 5=extra_dev_support,
            // 6..9=manufacturer_id (24-bit LE).
            Some(
                (payload[6] as u32)
                    | ((payload[7] as u32) << 8)
                    | ((payload[8] as u32) << 16),
            )
        }

        fn reserve_sdr(&mut self) -> Result<u16, String> {
            let (cc, payload) = self.command(IPMI_NETFN_STORAGE, 0, IPMI_CMD_RESERVE_SDR_REPO, &[])?;
            if cc != IPMI_CC_OK || payload.len() < 2 {
                return Err(format!("Reserve SDR Repository failed (cc=0x{cc:02x})"));
            }
            Ok(u16::from_le_bytes([payload[0], payload[1]]))
        }

        fn read_sdr_chunk(
            &mut self,
            res_id: u16,
            record_id: u16,
            offset: u8,
            len: u8,
        ) -> Result<(u8, Vec<u8>), String> {
            let res_bytes = res_id.to_le_bytes();
            let rec_bytes = record_id.to_le_bytes();
            let req = [
                res_bytes[0],
                res_bytes[1],
                rec_bytes[0],
                rec_bytes[1],
                offset,
                len,
            ];
            self.command(IPMI_NETFN_STORAGE, 0, IPMI_CMD_GET_SDR, &req)
        }

        /// Scan the BMC SDR repository and return all numeric Fan sensor descriptors.
        fn discover_fan_sdrs(&mut self) -> Result<Vec<IpmiFanSdr>, String> {
            let mut res_id = self.reserve_sdr()?;
            let mut record_id: u16 = 0x0000;
            let mut fans = Vec::new();

            for _ in 0..MAX_SDR_RECORDS {
                // Read the 5-byte SDR header first.
                let (cc, hdr) = match self.read_sdr_chunk(res_id, record_id, 0, 5)? {
                    (IPMI_CC_RESERVATION_CANCELED, _) => {
                        res_id = self.reserve_sdr()?;
                        self.read_sdr_chunk(res_id, record_id, 0, 5)?
                    }
                    other => other,
                };

                if cc != IPMI_CC_OK || hdr.len() < 7 {
                    break;
                }

                let next_record_id = u16::from_le_bytes([hdr[0], hdr[1]]);
                let rec_type = hdr[5];
                let rec_len = hdr[6] as usize;

                if rec_type == IPMI_SDR_TYPE_FULL_SENSOR && rec_len >= 43 {
                    let mut body = Vec::with_capacity(rec_len);
                    let mut offset: usize = 0;
                    let mut failed = false;

                    while offset < rec_len {
                        let want = ((rec_len - offset).min(SDR_CHUNK_SIZE as usize)) as u8;
                        let sdr_offset = (5 + offset) as u8;
                        let (chunk_cc, chunk) =
                            match self.read_sdr_chunk(res_id, record_id, sdr_offset, want)? {
                                (IPMI_CC_RESERVATION_CANCELED, _) => {
                                    res_id = self.reserve_sdr()?;
                                    self.read_sdr_chunk(res_id, record_id, sdr_offset, want)?
                                }
                                other => other,
                            };

                        if chunk_cc != IPMI_CC_OK || chunk.len() <= 2 {
                            failed = true;
                            break;
                        }
                        body.extend_from_slice(&chunk[2..]);
                        offset += chunk.len() - 2;
                    }

                    if !failed {
                        if let Some(fan_sdr) = parse_full_fan_sdr_body(&body) {
                            fans.push(fan_sdr);
                        }
                    }
                }

                if next_record_id == 0xFFFF || next_record_id == record_id {
                    break;
                }
                record_id = next_record_id;
            }

            Ok(fans)
        }

        /// Query current RPM for a single fan sensor. Returns `Ok(None)` when reading is unavailable.
        fn read_fan_rpm(&mut self, sdr: &IpmiFanSdr) -> Result<Option<u32>, String> {
            let (cc, payload) = self.command(
                IPMI_NETFN_SENSOR_EVENT,
                sdr.owner_lun,
                IPMI_CMD_GET_SENSOR_READING,
                &[sdr.sensor_num],
            )?;
            if cc != IPMI_CC_OK || payload.len() < 2 {
                return Ok(None);
            }
            let raw = payload[0];
            let flags = payload[1];
            // Bit 6 = scanning enabled (must be 1), Bit 5 = reading unavailable (must be 0).
            if (flags & 0x40) == 0 || (flags & 0x20) != 0 {
                return Ok(None);
            }
            Ok(convert_raw_rpm(sdr, raw))
        }

        /// Dell PowerEdge OEM fan control: switch between iDRAC Auto (`auto = true`) and Manual (`auto = false`).
        fn dell_set_auto_control(&mut self, auto: bool) -> Result<(), String> {
            let mode_byte = if auto { 0x01 } else { 0x00 };
            let (cc, _) = self.command(
                IPMI_NETFN_DELL_OEM,
                0,
                IPMI_CMD_DELL_FAN_CONTROL,
                &[0x01, mode_byte],
            )?;
            if cc != IPMI_CC_OK {
                return Err(format!(
                    "Dell iDRAC rejected IPMI fan mode command (cc=0x{cc:02x}); iDRAC firmware may have disabled raw fan control"
                ));
            }
            Ok(())
        }

        /// Dell PowerEdge OEM fan control: set global chassis fan duty cycle (`0..=100`%).
        fn dell_set_all_duty(&mut self, duty_percent: u8) -> Result<(), String> {
            let clamped = duty_percent.min(100);
            let (cc, _) = self.command(
                IPMI_NETFN_DELL_OEM,
                0,
                IPMI_CMD_DELL_FAN_CONTROL,
                &[0x02, 0xFF, clamped],
            )?;
            if cc != IPMI_CC_OK {
                return Err(format!(
                    "Dell iDRAC rejected IPMI fan speed {clamped}% (cc=0x{cc:02x})"
                ));
            }
            Ok(())
        }
    }

    struct IpmiCache {
        dev: IpmiDevice,
        fan_sdrs: Vec<IpmiFanSdr>,
        dell_controllable: bool,
        dell_manual_duty: Option<u8>,
    }

    fn state() -> &'static Mutex<Option<IpmiCache>> {
        static STATE: OnceLock<Mutex<Option<IpmiCache>>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(None))
    }

    fn read_dmi(field: &str) -> String {
        fs::read_to_string(format!("/sys/class/dmi/id/{field}"))
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn init_cache() -> Option<IpmiCache> {
        let mut dev = match IpmiDevice::open() {
            Ok(d) => d,
            Err(err) => {
                debug!(error = %err, "IPMI device not available for fan control");
                return None;
            }
        };

        let all_fan_sdrs = match dev.discover_fan_sdrs() {
            Ok(s) => s,
            Err(err) => {
                warn!(error = %err, "Failed scanning IPMI SDR fan sensors");
                Vec::new()
            }
        };

        // Keep only populated/readable fan sensors (Dell PowerEdge SDRs often include empty fan bays).
        let mut active_sdrs = Vec::new();
        for sdr in all_fan_sdrs {
            match dev.read_fan_rpm(&sdr) {
                Ok(Some(_)) => active_sdrs.push(sdr),
                Ok(None) => {
                    debug!(sensor_num = sdr.sensor_num, label = %sdr.label, "Skipping unavailable IPMI fan sensor");
                }
                Err(err) => {
                    debug!(sensor_num = sdr.sensor_num, error = %err, "Error probing IPMI fan sensor");
                }
            }
        }

        let dmi_dell = is_dell_poweredge_dmi(&read_dmi("sys_vendor"), &read_dmi("product_name"));
        let bmc_dell = dev.get_manufacturer_id() == Some(DELL_IANA_ENTERPRISE_ID);
        let dell_controllable = dmi_dell && bmc_dell;

        if !active_sdrs.is_empty() || dell_controllable {
            info!(
                fans = active_sdrs.len(),
                dell_controllable,
                "Initialized native Linux IPMI fan backend"
            );
        }

        Some(IpmiCache {
            dev,
            fan_sdrs: active_sdrs,
            dell_controllable,
            dell_manual_duty: None,
        })
    }

    fn with_cache<T>(f: impl FnOnce(&mut IpmiCache) -> T) -> Option<T> {
        let mut guard = state().lock().ok()?;
        if guard.is_none() {
            *guard = init_cache();
        }
        guard.as_mut().map(f)
    }

    /// Discover and read live IPMI fan sensors (plus Dell iDRAC global fan control if applicable).
    pub fn list_fans() -> Vec<FanSensor> {
        with_cache(|cache| {
            let mut sensors = Vec::new();
            let mut rpms = Vec::new();

            for sdr in &cache.fan_sdrs {
                let rpm = cache.dev.read_fan_rpm(sdr).ok().flatten();
                if let Some(r) = rpm {
                    rpms.push(r);
                }
                sensors.push(FanSensor {
                    id: format!("ipmi:fan:{}", sdr.sensor_num),
                    label: sdr.label.clone(),
                    rpm,
                    duty_percent: if cache.dell_controllable {
                        cache.dell_manual_duty
                    } else {
                        None
                    },
                    mode: if cache.dell_controllable && cache.dell_manual_duty.is_some() {
                        FanControlMode::Manual
                    } else {
                        FanControlMode::Auto
                    },
                    controllable: false,
                });
            }

            if cache.dell_controllable {
                let avg_rpm = if rpms.is_empty() {
                    None
                } else {
                    let sum: u64 = rpms.iter().map(|&r| r as u64).sum();
                    Some((sum / rpms.len() as u64) as u32)
                };
                let mode = if cache.dell_manual_duty.is_some() {
                    FanControlMode::Manual
                } else {
                    FanControlMode::Auto
                };
                // Place the controllable iDRAC chassis fan control entry first so it's front-and-center.
                sensors.insert(
                    0,
                    FanSensor {
                        id: DELL_ALL_FANS_ID.to_string(),
                        label: "Dell iDRAC Chassis Fans".to_string(),
                        rpm: avg_rpm,
                        duty_percent: cache.dell_manual_duty,
                        mode,
                        controllable: true,
                    },
                );
            }

            sensors
        })
        .unwrap_or_default()
    }

    pub fn is_dell_fan_id(fan_id: &str) -> bool {
        fan_id == DELL_ALL_FANS_ID
    }

    pub fn set_dell_fan(mode: FanControlMode, duty_percent: Option<u8>) -> Result<(), String> {
        let res = with_cache(|cache| {
            if !cache.dell_controllable {
                return Err("Dell iDRAC IPMI fan control is not supported on this node".to_string());
            }
            match mode {
                FanControlMode::Auto => {
                    cache.dev.dell_set_auto_control(true)?;
                    cache.dell_manual_duty = None;
                    info!("Restored Dell iDRAC fans to automatic control");
                    Ok(())
                }
                FanControlMode::Manual => {
                    let pct = duty_percent
                        .or(cache.dell_manual_duty)
                        .unwrap_or(50)
                        .min(100);
                    cache.dev.dell_set_auto_control(false)?;
                    cache.dev.dell_set_all_duty(pct)?;
                    cache.dell_manual_duty = Some(pct);
                    info!(duty_percent = pct, "Updated Dell iDRAC manual fan speed");
                    Ok(())
                }
            }
        });
        match res {
            Some(r) => r,
            None => Err("IPMI device (/dev/ipmi0) is unavailable".to_string()),
        }
    }

    pub fn reset_to_auto() -> Result<(), String> {
        let res = with_cache(|cache| {
            if !cache.dell_controllable {
                return Ok(());
            }
            cache.dev.dell_set_auto_control(true)?;
            cache.dell_manual_duty = None;
            info!("Restored Dell iDRAC fans to automatic control");
            Ok(())
        });
        res.unwrap_or(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dell_fan_sdr_body(sensor_num: u8, label: &str, m: u16, r_exp: i8) -> Vec<u8> {
        let mut body = vec![0u8; 43 + label.len()];
        body[0] = 0x20; // owner_id (BMC)
        body[1] = 0x00; // owner_lun = 0
        body[2] = sensor_num;
        body[7] = 0x04; // Fan sensor type
        body[8] = 0x01; // Threshold event/reading type
        body[15] = 0x00; // Unsigned analog format
        body[16] = 18; // RPM base unit
        body[18] = 0x00; // Linear
        body[19] = (m & 0xFF) as u8;
        body[20] = (((m >> 8) & 0x03) as u8) << 6;
        body[24] = ((r_exp as u8) & 0x0F) << 4;
        body[42] = 0xC0 | (label.len() as u8 & 0x1F); // 8-bit ASCII
        body[43..43 + label.len()].copy_from_slice(label.as_bytes());
        body
    }

    #[test]
    fn parses_dell_full_fan_sdr_and_converts_rpm() {
        // M = 120, B = 0, R_exp = 0 -> raw 30 = 3600 RPM
        let body = sample_dell_fan_sdr_body(0x30, "Fan1", 120, 0);
        let sdr = parse_full_fan_sdr_body(&body).expect("should parse fan SDR");
        assert_eq!(sdr.sensor_num, 0x30);
        assert_eq!(sdr.label, "Fan1");
        assert_eq!(sdr.m, 120);
        assert_eq!(sdr.b, 0);
        assert_eq!(sdr.r_exp, 0);
        assert_eq!(convert_raw_rpm(&sdr, 30), Some(3600));
        assert_eq!(convert_raw_rpm(&sdr, 0), Some(0));
    }

    #[test]
    fn handles_positive_r_exp_and_10bit_m() {
        // M = 300 (0x12C -> needs upper 2 bits), R_exp = 1 -> raw 2 = 6000 RPM
        let body = sample_dell_fan_sdr_body(0x31, "Fan2", 300, 1);
        let sdr = parse_full_fan_sdr_body(&body).expect("should parse");
        assert_eq!(sdr.m, 300);
        assert_eq!(sdr.r_exp, 1);
        assert_eq!(convert_raw_rpm(&sdr, 2), Some(6000));
    }

    #[test]
    fn skips_non_fan_and_discrete_fan_sensors() {
        let mut temp_body = sample_dell_fan_sdr_body(0x01, "Inlet Temp", 1, 0);
        temp_body[7] = 0x01; // Temperature
        assert!(parse_full_fan_sdr_body(&temp_body).is_none());

        let mut discrete_fan = sample_dell_fan_sdr_body(0x75, "Fan Redundancy", 1, 0);
        discrete_fan[8] = 0x0B; // Discrete redundancy reading type
        assert!(parse_full_fan_sdr_body(&discrete_fan).is_none());

        let mut no_analog_fan = sample_dell_fan_sdr_body(0x76, "Fan Presence", 1, 0);
        no_analog_fan[15] = 0xC0; // analog_fmt = 3 (no analog reading)
        assert!(parse_full_fan_sdr_body(&no_analog_fan).is_none());
    }

    #[test]
    fn decodes_6bit_packed_ascii_labels() {
        // "FAN1" in 6-bit packed ASCII:
        // 'F'=0x46 -> 0x26, 'A'=0x41 -> 0x21, 'N'=0x4E -> 0x2E, '1'=0x31 -> 0x11
        let packed: u32 = 0x26 | (0x21 << 6) | (0x2E << 12) | (0x11 << 18);
        let bytes = [
            (packed & 0xFF) as u8,
            ((packed >> 8) & 0xFF) as u8,
            ((packed >> 16) & 0xFF) as u8,
        ];
        assert_eq!(decode_sdr_id_string(0x80 | 3, &bytes), "FAN1");
    }

    #[test]
    fn sign_extension_works_for_10bit_and_4bit() {
        assert_eq!(sign_extend_i16(0x3FF, 10), -1);
        assert_eq!(sign_extend_i16(0x200, 10), -512);
        assert_eq!(sign_extend_i16(0x1FF, 10), 511);
        assert_eq!(sign_extend_i8(0x0F, 4), -1);
        assert_eq!(sign_extend_i8(0x08, 4), -8);
        assert_eq!(sign_extend_i8(0x07, 4), 7);
    }

    #[test]
    fn detects_dell_poweredge_dmi() {
        assert!(is_dell_poweredge_dmi("Dell Inc.", "PowerEdge R230"));
        assert!(is_dell_poweredge_dmi("Dell Inc.", "PowerEdge R730xd"));
        assert!(!is_dell_poweredge_dmi("Dell Inc.", "Vostro 3670"));
        assert!(!is_dell_poweredge_dmi("Supermicro", "X11SSH-F"));
    }
}
