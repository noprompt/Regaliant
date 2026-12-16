//! Guest memory imported as a dma-buf (Linux). AMD's driver refuses host pointers into shared
//! memory, where the Linux build keeps the guest's (RADV asks the kernel for anonymous pages
//! only), and the kernel looks up every page of a host pointer again at each submission. A
//! `udmabuf` of the same pages is pinned once, as other drivers do with a host pointer. The
//! runtime knows which file each address maps and gives the function that makes one
//! (`set_source`); where it cannot, the import is of the host pointer as before.

use ash::vk;
use std::ffi::CStr;
use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd};
use std::sync::OnceLock;

/// A dma-buf of [ptr, ptr + size), None where its memory is not a file's or there is no udmabuf.
pub type Source = fn(u64, u64) -> Option<OwnedFd>;
static SOURCE: OnceLock<Source> = OnceLock::new();

pub fn set_source(f: Source) {
    let _ = SOURCE.set(f);
}

pub const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;

/// The device extensions the imports need, where they are wanted on this device: AMD's, whose
/// host pointers are refused (`DS_LINUX_UDMABUF=1`: any device's, `0`: none).
pub fn extensions(vendor: u32, has: &dyn Fn(&CStr) -> bool) -> Option<[&'static CStr; 2]> {
    let wanted = match std::env::var("DS_LINUX_UDMABUF").ok().as_deref() {
        Some("0") => false,
        Some("1") => true,
        _ => vendor == 0x1002,
    };
    let names = [ash::khr::external_memory_fd::NAME, ash::ext::external_memory_dma_buf::NAME];
    (cfg!(target_os = "linux") && wanted && SOURCE.get().is_some() && names.iter().all(|n| has(n))).then_some(names)
}

#[derive(Clone)]
pub struct Importer(ash::khr::external_memory_fd::Device);

impl Importer {
    /// On a device made with `extensions`.
    pub fn new(instance: &ash::Instance, device: &ash::Device) -> Importer {
        Importer(ash::khr::external_memory_fd::Device::new(instance, device))
    }

    /// A dma-buf of [ptr, ptr + size) and the memory types it can be imported as.
    pub fn open(&self, ptr: u64, size: u64) -> Option<(OwnedFd, u32)> {
        let fd = SOURCE.get()?(ptr, size)?;
        let mut p = vk::MemoryFdPropertiesKHR::default();
        unsafe { self.0.get_memory_fd_properties(HANDLE, fd.as_raw_fd(), &mut p) }.ok()?;
        (p.memory_type_bits != 0).then_some((fd, p.memory_type_bits))
    }
}

/// `device.allocate_memory` of `ai` importing `fd`, the driver's once it succeeds.
/// # Safety
/// As `vkAllocateMemory`'s; `fd` from `Importer::open` for the allocation's size.
pub unsafe fn allocate(device: &ash::Device, ai: vk::MemoryAllocateInfo<'_>, fd: OwnedFd) -> Result<vk::DeviceMemory, vk::Result> {
    let mut imp = vk::ImportMemoryFdInfoKHR::default().handle_type(HANDLE).fd(fd.as_raw_fd());
    let m = unsafe { device.allocate_memory(&ai.push_next(&mut imp), None) }?;
    let _ = fd.into_raw_fd();
    Ok(m)
}
