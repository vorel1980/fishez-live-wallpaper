#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::win32::{wide, GetProcAddress, LoadLibraryW, BOOL, HWND};

type HRESULT = i32;

type FnD3D11CreateDeviceAndSwapChain = unsafe extern "system" fn(
    pAdapter: *mut c_void,
    DriverType: u32,
    Software: *mut c_void,
    Flags: u32,
    pFeatureLevels: *const u32,
    FeatureLevels: u32,
    SDKVersion: u32,
    pSwapChainDesc: *const DXGI_SWAP_CHAIN_DESC,
    ppSwapChain: *mut *mut c_void,
    ppDevice: *mut *mut c_void,
    pFeatureLevel: *mut u32,
    ppImmediateContext: *mut *mut c_void,
) -> HRESULT;

fn load_d3d11_create() -> Option<FnD3D11CreateDeviceAndSwapChain> {
    unsafe {
        let dll = LoadLibraryW(wide("d3d11.dll").as_ptr());
        if dll.is_null() {
            return None;
        }
        let proc = GetProcAddress(dll, b"D3D11CreateDeviceAndSwapChain\0".as_ptr());
        if proc.is_null() {
            return None;
        }
        Some(std::mem::transmute(proc))
    }
}

const D3D_DRIVER_TYPE_HARDWARE: u32 = 1;
const D3D_DRIVER_TYPE_WARP: u32 = 5;
const D3D11_SDK_VERSION: u32 = 7;
const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const DXGI_USAGE_RENDER_TARGET_OUTPUT: u32 = 1 << (1 + 4); // 0x20
const DXGI_SWAP_EFFECT_DISCARD: u32 = 0;
const DXGI_SWAP_EFFECT_FLIP_DISCARD: u32 = 4;

#[repr(C)]
struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

// IID_ID3D11Texture2D = {6f15aaf2-d208-4e89-9ab4-489535d34f9c}
const IID_ID3D11TEXTURE2D: GUID = GUID {
    data1: 0x6f15aaf2,
    data2: 0xd208,
    data3: 0x4e89,
    data4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
};

#[repr(C)]
struct DXGI_RATIONAL {
    Numerator: u32,
    Denominator: u32,
}

#[repr(C)]
struct DXGI_MODE_DESC {
    Width: u32,
    Height: u32,
    RefreshRate: DXGI_RATIONAL,
    Format: u32,
    ScanlineOrdering: u32,
    Scaling: u32,
}

#[repr(C)]
struct DXGI_SAMPLE_DESC {
    Count: u32,
    Quality: u32,
}

#[repr(C)]
struct DXGI_SWAP_CHAIN_DESC {
    BufferDesc: DXGI_MODE_DESC,
    SampleDesc: DXGI_SAMPLE_DESC,
    BufferUsage: u32,
    BufferCount: u32,
    OutputWindow: HWND,
    Windowed: BOOL,
    SwapEffect: u32,
    Flags: u32,
}

// Dynamically loaded from d3d11.dll via LoadLibraryW + GetProcAddress

#[inline]
unsafe fn com_vtable(obj: *mut c_void) -> *const *const c_void {
    *(obj as *const *const *const c_void)
}

#[inline]
unsafe fn com_release(obj: *mut c_void) {
    if !obj.is_null() {
        let vt = com_vtable(obj);
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
        f(obj);
    }
}

pub struct DxgiPresenter {
    device: *mut c_void,
    context: *mut c_void,
    swapchain: *mut c_void,
    backbuffer: *mut c_void,
    width: u32,
    height: u32,
}

impl DxgiPresenter {
    pub fn new(hwnd: HWND, width: i32, height: i32) -> Result<Self, HRESULT> {
        let Some(create_fn) = load_d3d11_create() else {
            return Err(-2);
        };
        let w = width.max(1) as u32;
        let h = height.max(1) as u32;

        // Try modern flip-model hardware first, then discard hardware, then WARP
        let attempts = [
            (D3D_DRIVER_TYPE_HARDWARE, DXGI_SWAP_EFFECT_FLIP_DISCARD, 2u32),
            (D3D_DRIVER_TYPE_HARDWARE, DXGI_SWAP_EFFECT_DISCARD, 1u32),
            (D3D_DRIVER_TYPE_WARP, DXGI_SWAP_EFFECT_FLIP_DISCARD, 2u32),
            (D3D_DRIVER_TYPE_WARP, DXGI_SWAP_EFFECT_DISCARD, 1u32),
        ];

        let mut last_hr = -1i32;
        for (driver, effect, count) in attempts {
            let desc = DXGI_SWAP_CHAIN_DESC {
                BufferDesc: DXGI_MODE_DESC {
                    Width: w,
                    Height: h,
                    RefreshRate: DXGI_RATIONAL { Numerator: 0, Denominator: 1 },
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ScanlineOrdering: 0,
                    Scaling: 0,
                },
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: count,
                OutputWindow: hwnd,
                Windowed: 1,
                SwapEffect: effect,
                Flags: 0,
            };

            let mut swapchain: *mut c_void = null_mut();
            let mut device: *mut c_void = null_mut();
            let mut context: *mut c_void = null_mut();
            let mut fl: u32 = 0;

            let hr = unsafe {
                create_fn(
                    null_mut(),
                    driver,
                    null_mut(),
                    0,
                    null(),
                    0,
                    D3D11_SDK_VERSION,
                    &desc,
                    &mut swapchain,
                    &mut device,
                    &mut fl,
                    &mut context,
                )
            };
            last_hr = hr;
            if hr >= 0 && !swapchain.is_null() && !device.is_null() && !context.is_null() {
                let mut presenter = Self {
                    device,
                    context,
                    swapchain,
                    backbuffer: null_mut(),
                    width: w,
                    height: h,
                };
                if presenter.acquire_backbuffer() >= 0 {
                    return Ok(presenter);
                }
            } else {
                unsafe {
                    com_release(swapchain);
                    com_release(context);
                    com_release(device);
                }
            }
        }
        Err(last_hr)
    }

    fn acquire_backbuffer(&mut self) -> HRESULT {
        unsafe {
            com_release(self.backbuffer);
            self.backbuffer = null_mut();
            let vt = com_vtable(self.swapchain);
            let get_buf: unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT =
                std::mem::transmute(*vt.add(9));
            get_buf(self.swapchain, 0, &IID_ID3D11TEXTURE2D, &mut self.backbuffer)
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        let w = width.max(1) as u32;
        let h = height.max(1) as u32;
        if w == self.width && h == self.height {
            return;
        }
        unsafe {
            com_release(self.backbuffer);
            self.backbuffer = null_mut();
            let vt = com_vtable(self.swapchain);
            let resize_buf: unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> HRESULT =
                std::mem::transmute(*vt.add(13));
            let hr = resize_buf(self.swapchain, 0, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, 0);
            if hr >= 0 {
                self.width = w;
                self.height = h;
                let _ = self.acquire_backbuffer();
            }
        }
    }

    pub fn present_bgra(&self, pixels: *const u32, width: i32, height: i32) -> HRESULT {
        if self.backbuffer.is_null() || pixels.is_null() {
            return -1;
        }
        if (width as u32) != self.width || (height as u32) != self.height {
            return -1;
        }
        unsafe {
            // ID3D11DeviceContext::UpdateSubresource (vtable slot 48)
            let cvt = com_vtable(self.context);
            let update_sub: unsafe extern "system" fn(
                *mut c_void,
                *mut c_void,
                u32,
                *const c_void,
                *const c_void,
                u32,
                u32,
            ) = std::mem::transmute(*cvt.add(48));
            let row_pitch = self.width * 4;
            update_sub(self.context, self.backbuffer, 0, null(), pixels as *const c_void, row_pitch, 0);

            // IDXGISwapChain::Present (vtable slot 8)
            let svt = com_vtable(self.swapchain);
            let present: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT =
                std::mem::transmute(*svt.add(8));
            present(self.swapchain, 0, 0)
        }
    }
}

impl Drop for DxgiPresenter {
    fn drop(&mut self) {
        unsafe {
            com_release(self.backbuffer);
            com_release(self.swapchain);
            com_release(self.context);
            com_release(self.device);
        }
    }
}
