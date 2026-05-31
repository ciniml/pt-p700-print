//! Output sinks for the command stream: a real USB device (`UsbSink`) or a
//! file for dry-run inspection (`FileSink`).

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use rusb::{Direction, GlobalContext, TransferType};
use thiserror::Error;

use crate::status::{Status, StatusError, STATUS_LEN};

/// Brother PT-P700 USB vendor ID.
pub const VID: u16 = 0x04F9;
/// Brother PT-P700 USB product ID.
pub const PID: u16 = 0x2061;

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("USB error: {0}")]
    Usb(#[from] rusb::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("status parse error: {0}")]
    Status(#[from] StatusError),
    #[error("PT-P700 not found (VID {VID:04X} PID {PID:04X}); is it connected and powered on?")]
    NotFound,
    #[error("status read returned {0} bytes (expected {STATUS_LEN})")]
    ShortStatus(usize),
}

/// A destination for the raster command byte stream.
pub trait Sink {
    /// Write all bytes to the printer/file.
    fn write_all(&mut self, data: &[u8]) -> Result<(), TransportError>;

    /// Read one 32-byte status block. Sinks that cannot read (files) return
    /// `Ok(None)`; callers use [`Sink::supports_status`] to branch beforehand.
    fn read_status(&mut self) -> Result<Option<Status>, TransportError>;

    /// Whether this sink can perform the status handshake.
    fn supports_status(&self) -> bool;
}

/// Writes the command stream to a file instead of a device (dry-run).
pub struct FileSink {
    file: File,
}

impl FileSink {
    pub fn create<P: AsRef<Path>>(path: P) -> Result<Self, TransportError> {
        Ok(Self {
            file: File::create(path)?,
        })
    }
}

impl Sink for FileSink {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TransportError> {
        self.file.write_all(data)?;
        Ok(())
    }

    fn read_status(&mut self) -> Result<Option<Status>, TransportError> {
        Ok(None)
    }

    fn supports_status(&self) -> bool {
        false
    }
}

/// A live USB connection to the printer via libusb (`rusb`).
pub struct UsbSink {
    handle: rusb::DeviceHandle<GlobalContext>,
    ep_in: u8,
    ep_out: u8,
    timeout: Duration,
}

impl UsbSink {
    /// Open the first connected PT-P700, detaching the kernel driver on Linux
    /// and claiming interface 0.
    pub fn open() -> Result<Self, TransportError> {
        let handle = rusb::open_device_with_vid_pid(VID, PID).ok_or(TransportError::NotFound)?;

        // On Linux the `usblp` kernel driver claims printer-class devices;
        // hand control to libusb for the duration of our session.
        #[cfg(target_os = "linux")]
        let _ = handle.set_auto_detach_kernel_driver(true);

        let (ep_in, ep_out) = find_bulk_endpoints(&handle);
        handle.claim_interface(0)?;

        Ok(Self {
            handle,
            ep_in,
            ep_out,
            timeout: Duration::from_secs(10),
        })
    }
}

/// Discover the bulk IN/OUT endpoint addresses, falling back to the spec
/// defaults (EP1 IN = 0x81, EP2 OUT = 0x02) if descriptors can't be read.
fn find_bulk_endpoints(handle: &rusb::DeviceHandle<GlobalContext>) -> (u8, u8) {
    let (mut ep_in, mut ep_out) = (0x81u8, 0x02u8);
    if let Ok(config) = handle.device().active_config_descriptor() {
        for interface in config.interfaces() {
            for desc in interface.descriptors() {
                for ep in desc.endpoint_descriptors() {
                    if ep.transfer_type() == TransferType::Bulk {
                        match ep.direction() {
                            Direction::In => ep_in = ep.address(),
                            Direction::Out => ep_out = ep.address(),
                        }
                    }
                }
            }
        }
    }
    (ep_in, ep_out)
}

impl Sink for UsbSink {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TransportError> {
        let mut sent = 0;
        while sent < data.len() {
            let n = self
                .handle
                .write_bulk(self.ep_out, &data[sent..], self.timeout)?;
            if n == 0 {
                return Err(TransportError::Usb(rusb::Error::Io));
            }
            sent += n;
        }
        Ok(())
    }

    fn read_status(&mut self) -> Result<Option<Status>, TransportError> {
        // Accumulate up to STATUS_LEN bytes across multiple bulk reads.
        //
        // The PT-P700 sometimes terminates a status transfer with a
        // zero-length packet (libusb returns `Ok(0)`), and a single bulk
        // read may also come back short of 32 bytes. Skip ZLPs, bound the
        // total wait by `self.timeout`, and only error if we never see a
        // complete block.
        use std::time::Instant;
        let mut buf = [0u8; STATUS_LEN];
        let mut filled = 0;
        let deadline = Instant::now() + self.timeout;
        while filled < STATUS_LEN {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(TransportError::ShortStatus(filled));
            }
            let n = self
                .handle
                .read_bulk(self.ep_in, &mut buf[filled..], remaining)?;
            if n == 0 {
                continue; // ZLP — keep waiting for the next packet
            }
            filled += n;
        }
        Ok(Some(Status::parse(&buf)?))
    }

    fn supports_status(&self) -> bool {
        true
    }
}
