//! Une lecture sur Internet avec WinHTTP : proxy, certificats et redirections sont ceux de Windows.
use windows::Win32::Networking::WinHttp::*;
use windows::core::*;

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
fn open(h: *mut core::ffi::c_void) -> Result<Handle> { if h.is_null() { Err(Error::from_thread()) } else { Ok(Handle(h)) } }

/// Code de réponse et contenu, `max` octets au plus. Bloquant.
pub fn get(url: &str, max: usize, timeout: i32) -> Result<(u32, Vec<u8>)> {
    let bad = || Error::new(windows::Win32::Foundation::E_INVALIDARG, "adresse invalide");
    let (secure, rest) = match url.split_once("://") { Some(("https", r)) => (true, r), Some(("http", r)) => (false, r), _ => return Err(bad()) };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match host.split_once(':') { Some((h, p)) => (h, p.parse().map_err(|_| bad())?), None => (host, if secure { 443 } else { 80 }) };
    unsafe {
        // Certains sites refusent une demande sans nom d'application.
        let agent = HSTRING::from(concat!("OrbitWeave/", env!("CARGO_PKG_VERSION")));
        let s = open(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, timeout, timeout, timeout, timeout)?;
        let c = open(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?;
        let path = HSTRING::from(if path.is_empty() { "/" } else { path });
        let r = open(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { Default::default() }))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut size, std::ptr::null_mut())?;
        let (mut out, mut part) = (vec![], vec![0u8; 65536]);
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n)?;
            if n == 0 { return Ok((status, out)) }
            out.extend_from_slice(&part[..n as usize]);
            if out.len() > max { return Err(Error::new(windows::Win32::Foundation::E_OUTOFMEMORY, "réponse trop longue")) }
        }
    }
}
