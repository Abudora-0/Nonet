//! The one way Nonet goes online: a plain GET from the icon library's host, used by the Icons
//! page. The background program never does this.

use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const HOST: PCWSTR = w!("cdn.jsdelivr.net");
/// The largest list is under 1 MB and pictures are far smaller.
const LIMIT: usize = 4 * 1024 * 1024;

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn open(h: *mut core::ffi::c_void) -> Result<Handle, String> {
    if h.is_null() {
        Err("Windows could not start the download.".into())
    } else {
        Ok(Handle(h))
    }
}

/// Reads `https://cdn.jsdelivr.net<path>`.
pub fn get(path: &str) -> Result<Vec<u8>, String> {
    let offline = |_| "Could not reach the icon library. Check your internet connection.".to_string();
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let session = open(WinHttpOpen(w!("Nonet"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 10000, 15000).map_err(offline)?;
        let connect = open(WinHttpConnect(session.0, HOST, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = open(WinHttpOpenRequest(connect.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(offline)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(offline)?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(offline)?;
        if status != 200 {
            return Err(format!("The icon library answered with error {status}."));
        }
        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut got = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut _, chunk.len() as u32, &mut got).map_err(offline)?;
            if got == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&chunk[..got as usize]);
            if body.len() > LIMIT {
                return Err("That file is too large.".into());
            }
        }
    }
}
