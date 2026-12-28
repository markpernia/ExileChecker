//! One window, one frame per attempt. COM objects and mapped pixels stay on the worker.
use crate::vision::{Image, Panel};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub struct Scan {
    pub width: u32,
    pub height: u32,
    pub panel: Option<Panel>,
}

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{E_FAIL, HWND},
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::IDXGIDevice},
        System::{
            Com::{CO_MTA_USAGE_COOKIE, CoDecrementMTAUsage, CoIncrementMTAUsage},
            WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
        },
    },
    core::{ComInterface, Error, Result, factory},
};

// windows-rs caches agile WinRT factories across capture workers. Keep the
// process MTA alive between scans even when the last worker retires. This
// holds no device, frame pool, OCR engine or window reference.
pub(crate) struct CaptureRuntime(CO_MTA_USAGE_COOKIE);
impl CaptureRuntime {
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: Each successful increment has one matching decrement below.
        unsafe { CoIncrementMTAUsage().map(Self) }
    }
}
impl Drop for CaptureRuntime {
    fn drop(&mut self) {
        // SAFETY: This guard owns the cookie for its entire lifetime.
        unsafe {
            let _ = CoDecrementMTAUsage(self.0);
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn failed() -> Error {
    Error::from(E_FAIL)
}

#[test]
#[ignore = "requires Windows Graphics Capture and a hardware D3D device"]
fn repeated_capture_worker_restart() {
    let _runtime = CaptureRuntime::new().unwrap();
    // Exercise both an idle/focus retirement and a retry on the same thread.
    // No window or screenshot is needed to reproduce a factory lifetime bug.
    for _ in 0..12 {
        std::thread::spawn(|| {
            for _ in 0..2 {
                drop(Graphics::new().expect("initialize capture worker"));
            }
        })
        .join()
        .unwrap();
    }
}

// Worker-local state. Keep the device warm while the game is focused.
// No capture session or texture is retained between activations.
pub struct Graphics {
    reader: crate::reward_text::Reader,
    item: std::cell::RefCell<Option<(isize, GraphicsCaptureItem)>>,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    runtime: IDirect3DDevice,
    _apartment: Apartment,
}
impl Graphics {
    pub fn new() -> Result<Self> {
        // SAFETY: The worker initializes and releases COM on the same thread.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let _apartment = Apartment;
            if !GraphicsCaptureSession::IsSupported()? {
                return Err(failed());
            }
            #[cfg(test)]
            let t = std::time::Instant::now();
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let device = device.ok_or_else(failed)?;
            let ctx = ctx.ok_or_else(failed)?;
            let runtime: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
            #[cfg(test)]
            println!("D3D ready {:?}", t.elapsed());
            Ok(Self {
                reader: Default::default(),
                item: Default::default(),
                device,
                ctx,
                runtime,
                _apartment,
            })
        }
    }
    // Map one frame per attempt. Start only after the requested opening delay.
    pub fn capture<T>(
        &self,
        hwnd: isize,
        active: impl Fn() -> bool,
        not_before: Instant,
        deliver: impl FnOnce(Scan) -> T,
    ) -> Result<T> {
        let deadline = not_before.max(Instant::now()) + Duration::from_millis(500);
        // SAFETY: D3D objects stay on this worker. The mapped pixels are
        // read only within the texture bounds, before Unmap.
        unsafe {
            #[cfg(test)]
            let t = std::time::Instant::now();
            if !active() || Instant::now() >= deadline {
                return Err(failed());
            }
            let Self {
                device,
                ctx,
                runtime,
                ..
            } = self;
            // Reuse only the window identity on this focused game's worker.
            // Each request still closes its frame pool and capture session.
            let mut cached = self.item.borrow_mut();
            if cached.as_ref().is_none_or(|(id, _)| *id != hwnd) {
                let interop: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, _>()?;
                *cached = Some((hwnd, interop.CreateForWindow(HWND(hwnd))?));
            }
            let item = cached.as_ref().ok_or_else(failed)?.1.clone();
            drop(cached);
            let size = item.Size()?;
            if size.Width <= 0
                || size.Height <= 0
                || i64::from(size.Width) * i64::from(size.Height) > 34_000_000
            {
                return Err(failed());
            }
            #[cfg(test)]
            println!("Item ready {:?}", t.elapsed());
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                runtime,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let (tx, rx) = mpsc::sync_channel(1);
            let token = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))?;
            let result = (|| {
                if !active() || Instant::now() >= deadline {
                    return Err(failed());
                }
                while let Some(left) = not_before.checked_duration_since(Instant::now()) {
                    if !active() {
                        return Err(failed());
                    }
                    std::thread::sleep(left.min(Duration::from_millis(10)));
                }
                if !active() {
                    return Err(failed());
                }
                session.StartCapture()?;
                let mut staging = None; // A static window may not produce another frame. Release a
                // canceled request promptly so a second click can run.
                loop {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() || !active() {
                        return Err(failed());
                    }
                    match rx.recv_timeout(remaining.min(Duration::from_millis(25))) {
                        Ok(()) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Err(failed()),
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    }
                }
                if !active() || Instant::now() >= deadline {
                    return Err(failed());
                }
                #[cfg(test)]
                println!("Frame ready {:?}", t.elapsed());
                let frame = pool.TryGetNextFrame()?;
                let actual = frame.ContentSize()?;
                if actual.Width != size.Width || actual.Height != size.Height {
                    return Err(failed());
                }
                let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let source: ID3D11Texture2D = surface.GetInterface()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                source.GetDesc(&mut desc);
                if desc.Width != size.Width as u32 || desc.Height != size.Height as u32 {
                    return Err(failed());
                }
                desc.Usage = D3D11_USAGE_STAGING;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.BindFlags = 0;
                desc.MiscFlags = 0;
                device.CreateTexture2D(&desc, None, Some(&mut staging))?;
                let staging = staging.as_ref().ok_or_else(failed)?;
                ctx.CopyResource(staging, &source);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let valid = !mapped.pData.is_null()
                    && mapped.RowPitch >= desc.Width * 4
                    && (mapped.RowPitch as usize)
                        .checked_mul(desc.Height as usize)
                        .is_some_and(|n| n <= isize::MAX as usize);
                if valid {
                    // Check for an empty/black frame without storing the screenshot.
                    let visible = (0..desc.Height).step_by(8).any(|y| {
                        let row = mapped
                            .pData
                            .cast::<u8>()
                            .add(y as usize * mapped.RowPitch as usize);
                        std::slice::from_raw_parts(row, desc.Width as usize * 4)
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .step_by(8)
                            .any(|px| px[..3].iter().any(|&v| v > 8))
                    });
                    let mut text = None;
                    let mut panel = if visible && active() {
                        let pitch = mapped.RowPitch as usize;
                        let width = desc.Width as usize;
                        let height = desc.Height as usize;
                        let data =
                            std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * height);
                        #[cfg(test)]
                        let recognition = Instant::now();
                        let image = Image {
                            data,
                            width,
                            height,
                            pitch,
                        };
                        let result = image.detect();
                        if let Some(p) = &result {
                            text = crate::reward_text::Batch::prepare(&image, p);
                        }
                        #[cfg(test)]
                        println!("Recognition {width}x{height} {:?}", recognition.elapsed());
                        result
                    } else {
                        None
                    };
                    ctx.Unmap(staging, 0);
                    if let (Some(batch), Some(p)) = (text, &mut panel)
                        && active()
                    {
                        self.reader.resolve(batch, p);
                    }
                    if visible {
                        return Ok(Scan {
                            width: desc.Width,
                            height: desc.Height,
                            panel,
                        });
                    }
                } else {
                    ctx.Unmap(staging, 0);
                }
                Err(failed())
            })();
            // Mapped pixels and texture guards are gone. Let the tray paint
            // independently of the compositor's synchronous session teardown.
            let result = result.map(deliver);
            let _ = session.Close();
            let _ = pool.RemoveFrameArrived(token);
            let _ = pool.Close();
            result
        }
    }
}
