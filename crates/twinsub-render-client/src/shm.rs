use std::io;
use std::slice;

/// Cross-platform named shared memory buffer partitioned into fixed Ping-Pong RGBA slots.
pub struct SharedFrameBuffer {
    name: String,
    slot_capacity_bytes: usize,
    num_slots: usize,
    #[cfg(unix)]
    total_bytes: usize,
    ptr: *mut u8,
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    owner: bool,
}

// SAFETY: The underlying OS mapping is owned exclusively by this handle and accessed
// strictly under synchronized host/worker request-response turns.
unsafe impl Send for SharedFrameBuffer {}

impl SharedFrameBuffer {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn slot_capacity_bytes(&self) -> usize {
        self.slot_capacity_bytes
    }

    pub fn num_slots(&self) -> usize {
        self.num_slots
    }

    pub fn slot_slice(&self, slot_index: u8, byte_len: usize) -> io::Result<&[u8]> {
        let idx = slot_index as usize;
        if idx >= self.num_slots {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("slot index {idx} out of bounds ({})", self.num_slots),
            ));
        }
        if byte_len > self.slot_capacity_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "requested {byte_len} bytes exceeds slot capacity {}",
                    self.slot_capacity_bytes
                ),
            ));
        }
        let offset = idx * self.slot_capacity_bytes;
        // SAFETY: offset + byte_len <= total_bytes is guaranteed by checks above.
        Ok(unsafe { slice::from_raw_parts(self.ptr.add(offset), byte_len) })
    }

    pub fn slot_slice_mut(&mut self, slot_index: u8, byte_len: usize) -> io::Result<&mut [u8]> {
        let idx = slot_index as usize;
        if idx >= self.num_slots {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("slot index {idx} out of bounds ({})", self.num_slots),
            ));
        }
        if byte_len > self.slot_capacity_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "requested {byte_len} bytes exceeds slot capacity {}",
                    self.slot_capacity_bytes
                ),
            ));
        }
        let offset = idx * self.slot_capacity_bytes;
        // SAFETY: offset + byte_len <= total_bytes is guaranteed by checks above.
        Ok(unsafe { slice::from_raw_parts_mut(self.ptr.add(offset), byte_len) })
    }

    #[cfg(windows)]
    pub fn create(name: &str, slot_capacity_bytes: usize, num_slots: u8) -> io::Result<Self> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS,
            PAGE_READWRITE,
        };

        let n_slots = num_slots.max(1) as usize;
        let total_bytes = slot_capacity_bytes
            .checked_mul(n_slots)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM size overflow"))?;
        let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        let high = ((total_bytes as u64) >> 32) as u32;
        let low = (total_bytes as u64 & 0xFFFF_FFFF) as u32;

        // SAFETY: `wide` is NUL-terminated UTF-16; pagefile-backed mapping with PAGE_READWRITE.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                high,
                low,
                wide.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }

        let addr: MEMORY_MAPPED_VIEW_ADDRESS =
            unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, total_bytes) };
        if addr.Value.is_null() {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(err);
        }

        Ok(Self {
            name: name.to_string(),
            slot_capacity_bytes,
            num_slots: n_slots,
            ptr: addr.Value as *mut u8,
            handle,
        })
    }

    #[cfg(windows)]
    pub fn open(name: &str, slot_capacity_bytes: usize, num_slots: u8) -> io::Result<Self> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{
            FILE_MAP_ALL_ACCESS, MapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS, OpenFileMappingW,
        };

        let n_slots = num_slots.max(1) as usize;
        let total_bytes = slot_capacity_bytes
            .checked_mul(n_slots)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM size overflow"))?;
        let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();

        let handle = unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }

        let addr: MEMORY_MAPPED_VIEW_ADDRESS =
            unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, total_bytes) };
        if addr.Value.is_null() {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(err);
        }

        Ok(Self {
            name: name.to_string(),
            slot_capacity_bytes,
            num_slots: n_slots,
            ptr: addr.Value as *mut u8,
            handle,
        })
    }

    #[cfg(unix)]
    pub fn create(name: &str, slot_capacity_bytes: usize, num_slots: u8) -> io::Result<Self> {
        use std::ffi::CString;
        let n_slots = num_slots.max(1) as usize;
        let total_bytes = slot_capacity_bytes
            .checked_mul(n_slots)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM size overflow"))?;
        let c_name = CString::new(name)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid SHM name"))?;

        let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o600) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        if unsafe { libc::ftruncate(fd, total_bytes as libc::off_t) } != 0 {
            let err = io::Error::last_os_error();
            unsafe {
                libc::close(fd);
                libc::shm_unlink(c_name.as_ptr());
            }
            return Err(err);
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                total_bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        unsafe { libc::close(fd) };
        if ptr == libc::MAP_FAILED {
            let err = io::Error::last_os_error();
            unsafe { libc::shm_unlink(c_name.as_ptr()) };
            return Err(err);
        }
        Ok(Self {
            name: name.to_string(),
            slot_capacity_bytes,
            num_slots: n_slots,
            total_bytes,
            ptr: ptr as *mut u8,
            owner: true,
        })
    }

    #[cfg(unix)]
    pub fn open(name: &str, slot_capacity_bytes: usize, num_slots: u8) -> io::Result<Self> {
        use std::ffi::CString;
        let n_slots = num_slots.max(1) as usize;
        let total_bytes = slot_capacity_bytes
            .checked_mul(n_slots)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM size overflow"))?;
        let c_name = CString::new(name)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid SHM name"))?;

        let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDWR, 0o600) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                total_bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        unsafe { libc::close(fd) };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            name: name.to_string(),
            slot_capacity_bytes,
            num_slots: n_slots,
            total_bytes,
            ptr: ptr as *mut u8,
            owner: false,
        })
    }
}

impl Drop for SharedFrameBuffer {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Memory::{MEMORY_MAPPED_VIEW_ADDRESS, UnmapViewOfFile};
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.ptr as *mut _,
            });
            if !self.handle.is_null() {
                let _ = CloseHandle(self.handle);
            }
        }
        #[cfg(unix)]
        unsafe {
            let _ = libc::munmap(self.ptr as *mut libc::c_void, self.total_bytes);
            if self.owner {
                if let Ok(c_name) = std::ffi::CString::new(self.name.as_str()) {
                    let _ = libc::shm_unlink(c_name.as_ptr());
                }
            }
        }
    }
}
