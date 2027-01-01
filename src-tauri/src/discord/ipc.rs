use std::io::{self, Read, Write};
use std::time::Duration;

use serde_json::Value;

use super::protocol::MAX_FRAME_BYTES;

/// Timeout for handshake/RPC setup reads and all writes.
pub const SETUP_TIMEOUT: Duration = Duration::from_secs(15);

/// Longer timeout for the interactive OAuth `AUTHORIZE` prompt, which waits
/// for the user to approve the request inside the Discord client.
pub const AUTHORIZE_TIMEOUT: Duration = Duration::from_secs(120);

#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;

    pub type Handle = isize;

    pub const INVALID_HANDLE_VALUE: Handle = -1;

    pub const GENERIC_READ: u32 = 0x8000_0000;
    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    pub const FILE_SHARE_READ: u32 = 0x0000_0001;
    pub const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    pub const OPEN_EXISTING: u32 = 3;
    pub const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    pub const DUPLICATE_SAME_ACCESS: u32 = 0x0000_0002;

    pub const ERROR_IO_PENDING: i32 = 997;
    pub const ERROR_BROKEN_PIPE: i32 = 109;
    pub const ERROR_PIPE_NOT_CONNECTED: i32 = 233;
    pub const ERROR_NO_DATA: i32 = 232;

    pub const WAIT_OBJECT_0: u32 = 0;
    pub const WAIT_TIMEOUT: u32 = 0x102;
    pub const WAIT_FAILED: u32 = u32::MAX;
    pub const INFINITE: u32 = u32::MAX;

    /// Layout matches the Win32 `OVERLAPPED` structure on both x86 and x64.
    #[repr(C)]
    pub struct Overlapped {
        pub internal: usize,
        pub internal_high: usize,
        pub offset: u32,
        pub offset_high: u32,
        pub event: Handle,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateFileW(
            lp_file_name: *const u16,
            desired_access: u32,
            share_mode: u32,
            security_attributes: *const c_void,
            creation_disposition: u32,
            flags_and_attributes: u32,
            template_file: *mut c_void,
        ) -> Handle;

        pub fn ReadFile(
            file: Handle,
            buffer: *mut c_void,
            bytes_to_read: u32,
            bytes_read: *mut u32,
            overlapped: *mut Overlapped,
        ) -> i32;

        pub fn WriteFile(
            file: Handle,
            buffer: *const c_void,
            bytes_to_write: u32,
            bytes_written: *mut u32,
            overlapped: *mut Overlapped,
        ) -> i32;

        pub fn GetOverlappedResult(
            file: Handle,
            overlapped: *mut Overlapped,
            bytes_transferred: *mut u32,
            wait: i32,
        ) -> i32;

        pub fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        pub fn CreateEventW(
            event_attributes: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> Handle;
        pub fn CloseHandle(object: Handle) -> i32;
        pub fn CancelIoEx(file: Handle, overlapped: *mut Overlapped) -> i32;

        pub fn DuplicateHandle(
            source_process: Handle,
            source_handle: Handle,
            target_process: Handle,
            target_handle: *mut Handle,
            desired_access: u32,
            inherit_handle: i32,
            options: u32,
        ) -> i32;

        pub fn GetCurrentProcess() -> Handle;
    }
}

#[cfg(target_os = "windows")]
pub struct IpcStream {
    handle: win32::Handle,
    timeout: Option<Duration>,
}

#[cfg(target_os = "windows")]
impl Drop for IpcStream {
    fn drop(&mut self) {
        if self.handle != 0 && self.handle != win32::INVALID_HANDLE_VALUE {
            unsafe {
                win32::CloseHandle(self.handle);
            }
            self.handle = win32::INVALID_HANDLE_VALUE;
        }
    }
}

#[cfg(target_os = "windows")]
fn create_event() -> io::Result<win32::Handle> {
    let handle = unsafe { win32::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if handle == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(handle)
    }
}

#[cfg(target_os = "windows")]
fn map_read_error(error: io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(win32::ERROR_BROKEN_PIPE)
        | Some(win32::ERROR_PIPE_NOT_CONNECTED)
        | Some(win32::ERROR_NO_DATA) => {
            io::Error::new(io::ErrorKind::UnexpectedEof, "Discord IPC pipe closed")
        }
        _ => error,
    }
}

#[cfg(target_os = "windows")]
fn map_write_error(error: io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(win32::ERROR_BROKEN_PIPE)
        | Some(win32::ERROR_PIPE_NOT_CONNECTED)
        | Some(win32::ERROR_NO_DATA) => {
            io::Error::new(io::ErrorKind::BrokenPipe, "Discord IPC pipe closed")
        }
        _ => error,
    }
}

/// Waits for a pending overlapped operation, cancelling and draining it before
/// returning on timeout so the caller's buffer stays valid until the kernel is
/// done with it.
#[cfg(target_os = "windows")]
fn wait_for_overlapped(
    handle: win32::Handle,
    overlapped: &mut win32::Overlapped,
    timeout: Option<Duration>,
    operation: &str,
) -> io::Result<u32> {
    let wait_ms = match timeout {
        Some(duration) => {
            let millis = duration.as_millis();
            millis.clamp(1, u32::MAX as u128) as u32
        }
        None => win32::INFINITE,
    };

    let wait = unsafe { win32::WaitForSingleObject(overlapped.event, wait_ms) };
    if wait == win32::WAIT_OBJECT_0 {
        let mut transferred = 0u32;
        let ok = unsafe {
            win32::GetOverlappedResult(handle, overlapped, &mut transferred, 0)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        return Ok(transferred);
    }

    let error = if wait == win32::WAIT_TIMEOUT {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("Discord IPC {operation} timed out"),
        )
    } else if wait == win32::WAIT_FAILED {
        io::Error::last_os_error()
    } else {
        io::Error::other(format!(
            "Discord IPC {operation} wait failed (status {wait})"
        ))
    };

    unsafe {
        win32::CancelIoEx(handle, overlapped);
        let mut transferred = 0u32;
        // Blocks until the cancellation completes, releasing the OVERLAPPED
        // and buffer references held by the kernel.
        win32::GetOverlappedResult(handle, overlapped, &mut transferred, 1);
    }
    Err(error)
}

#[cfg(target_os = "windows")]
fn perform_read(
    handle: win32::Handle,
    buf: &mut [u8],
    timeout: Option<Duration>,
) -> io::Result<usize> {
    if buf.is_empty() {
        return Ok(0);
    }

    let event = create_event()?;
    let mut overlapped = win32::Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event,
    };
    let mut transferred = 0u32;
    let chunk = buf.len().min(u32::MAX as usize) as u32;

    let ok = unsafe {
        win32::ReadFile(
            handle,
            buf.as_mut_ptr().cast(),
            chunk,
            &mut transferred,
            &mut overlapped,
        )
    };

    let result = if ok != 0 {
        Ok(transferred as usize)
    } else {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(win32::ERROR_IO_PENDING) {
            wait_for_overlapped(handle, &mut overlapped, timeout, "read")
                .map(|count| count as usize)
        } else {
            Err(map_read_error(error))
        }
    };

    unsafe {
        win32::CloseHandle(event);
    }
    result.map_err(map_read_error)
}

#[cfg(target_os = "windows")]
fn perform_write(
    handle: win32::Handle,
    buf: &[u8],
    timeout: Option<Duration>,
) -> io::Result<usize> {
    if buf.is_empty() {
        return Ok(0);
    }

    let event = create_event()?;
    let mut overlapped = win32::Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event,
    };
    let mut transferred = 0u32;
    let chunk = buf.len().min(u32::MAX as usize) as u32;

    let ok = unsafe {
        win32::WriteFile(
            handle,
            buf.as_ptr().cast(),
            chunk,
            &mut transferred,
            &mut overlapped,
        )
    };

    let result = if ok != 0 {
        Ok(transferred as usize)
    } else {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(win32::ERROR_IO_PENDING) {
            wait_for_overlapped(handle, &mut overlapped, timeout, "write")
                .map(|count| count as usize)
        } else {
            Err(map_write_error(error))
        }
    };

    unsafe {
        win32::CloseHandle(event);
    }
    result.map_err(map_write_error)
}

#[cfg(target_os = "windows")]
impl IpcStream {
    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.timeout = timeout;
        Ok(())
    }

    pub fn try_clone(&self) -> io::Result<IpcStream> {
        let mut target: win32::Handle = 0;
        let ok = unsafe {
            win32::DuplicateHandle(
                win32::GetCurrentProcess(),
                self.handle,
                win32::GetCurrentProcess(),
                &mut target,
                0,
                0,
                win32::DUPLICATE_SAME_ACCESS,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(IpcStream {
            handle: target,
            timeout: self.timeout,
        })
    }
}

#[cfg(target_os = "windows")]
impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        perform_read(self.handle, buf, self.timeout)
    }
}

#[cfg(target_os = "windows")]
impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        perform_write(self.handle, buf, self.timeout)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
pub struct IpcStream {
    stream: std::os::unix::net::UnixStream,
}

#[cfg(not(target_os = "windows"))]
impl IpcStream {
    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)?;
        self.stream.set_write_timeout(timeout)
    }

    pub fn try_clone(&self) -> io::Result<IpcStream> {
        self.stream
            .try_clone()
            .map(|stream| IpcStream { stream })
    }
}

#[cfg(not(target_os = "windows"))]
impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.read(buf)
    }
}

#[cfg(not(target_os = "windows"))]
impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(target_os = "windows")]
fn connect_candidate(index: u8) -> Option<IpcStream> {
    let path = format!(r"\\.\pipe\discord-ipc-{index}");
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        win32::CreateFileW(
            wide.as_ptr(),
            win32::GENERIC_READ | win32::GENERIC_WRITE,
            win32::FILE_SHARE_READ | win32::FILE_SHARE_WRITE,
            std::ptr::null(),
            win32::OPEN_EXISTING,
            win32::FILE_FLAG_OVERLAPPED,
            std::ptr::null_mut(),
        )
    };

    if handle == 0 || handle == win32::INVALID_HANDLE_VALUE {
        return None;
    }

    Some(IpcStream {
        handle,
        timeout: Some(SETUP_TIMEOUT),
    })
}

#[cfg(not(target_os = "windows"))]
fn connect_candidate(index: u8) -> Option<IpcStream> {
    let mut dirs = Vec::new();
    if let Ok(tmpdir) = std::env::var("TMPDIR") {
        let trimmed = tmpdir.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            dirs.push(std::path::PathBuf::from(trimmed));
        }
    }
    let fallback = std::path::PathBuf::from("/tmp");
    if !dirs.contains(&fallback) {
        dirs.push(fallback);
    }

    for dir in dirs {
        let path = dir.join(format!("discord-ipc-{index}"));
        if let Ok(stream) = std::os::unix::net::UnixStream::connect(path) {
            let mut stream = IpcStream { stream };
            let _ = stream.set_timeout(Some(SETUP_TIMEOUT));
            return Some(stream);
        }
    }
    None
}

/// Scans Discord IPC endpoints 0..=9 and returns the first connectable stream.
pub fn connect() -> io::Result<(IpcStream, u8)> {
    for index in 0..=9 {
        if let Some(stream) = connect_candidate(index) {
            return Ok((stream, index));
        }
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no Discord IPC endpoint found",
    ))
}

pub fn read_frame(stream: &mut IpcStream) -> io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    stream.read_exact(&mut header)?;

    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;

    if length > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Discord IPC frame too large: {length} bytes"),
        ));
    }

    let mut body = vec![0u8; length];
    stream.read_exact(&mut body)?;

    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid Discord IPC JSON: {error}"),
            )
        })?
    };

    Ok((opcode, value))
}

pub fn write_frame(stream: &mut IpcStream, opcode: u32, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    if body.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Discord IPC frame too large: {} bytes", body.len()),
        ));
    }

    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());

    stream.write_all(&header)?;
    stream.write_all(&body)?;
    stream.flush()
}
