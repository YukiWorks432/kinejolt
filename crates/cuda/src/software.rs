use super::{Allocate, Driver, Failure, Format, Free, Handle, Image, Kernel, Push, Status, check};
use kinejolt_core::{Rect, RenderPlan};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard};
use windows_sys::Win32::Foundation::ERROR_MOD_NOT_FOUND;

type Init = unsafe extern "system" fn(u32) -> Status;
type GetDevice = unsafe extern "system" fn(*mut i32, i32) -> Status;
type Retain = unsafe extern "system" fn(*mut Handle, i32) -> Status;
type Release = unsafe extern "system" fn(i32) -> Status;
type CreateStream = unsafe extern "system" fn(*mut Handle, u32) -> Status;
type AllocateHost = unsafe extern "system" fn(*mut Handle, usize, u32) -> Status;
type Upload = unsafe extern "system" fn(u64, *const c_void, usize, Handle) -> Status;
type Download = unsafe extern "system" fn(Handle, u64, usize, Handle) -> Status;
const STREAM_NON_BLOCKING: u32 = 1;
const CUDA_ERROR_NO_DEVICE: Status = 100;
const CUDA_ERROR_NO_BINARY_FOR_GPU: Status = 209;
const CUDA_ERROR_UNSUPPORTED_PTX_VERSION: Status = 222;

struct Api {
    release: Release,
    destroy_stream: Push,
    allocate_host: AllocateHost,
    free_host: Push,
    upload: Upload,
    download: Download,
}

// 最初の描画で CUDA を初期化し、以降のフレームで再利用する。
#[derive(Default)]
pub struct Renderer(Mutex<RendererState>);

impl Renderer {
    pub fn lock(&self) -> Result<MutexGuard<'_, RendererState>, Failure> {
        self.0
            .lock()
            .map_err(|_| Failure("CUDA software renderer lock", 0))
    }
}

#[derive(Default)]
pub struct RendererState(Option<Result<Software, Failure>>);

impl RendererState {
    #[cfg(feature = "benchmark")]
    pub fn device_info(&self) -> Result<(String, i32), Failure> {
        type Name = unsafe extern "system" fn(*mut i8, i32, i32) -> Status;
        type Version = unsafe extern "system" fn(*mut i32) -> Status;
        let device = &self
            .0
            .as_ref()
            .ok_or(Failure("CUDA device is not initialized", 0))?
            .as_ref()
            .map_err(|error| *error)?
            .device;
        let library = &device.driver._library;
        let get_name = symbol!(library, "cuDeviceGetName", Name);
        let get_version = symbol!(library, "cuDriverGetVersion", Version);
        let mut name = [0_u8; 256];
        let mut version = 0;
        check("cuDeviceGetName", unsafe {
            get_name(name.as_mut_ptr().cast(), name.len() as i32, device.ordinal)
        })?;
        check("cuDriverGetVersion", unsafe { get_version(&mut version) })?;
        let name = std::ffi::CStr::from_bytes_until_nul(&name)
            .map_err(|_| Failure("CUDA device name", 0))?;
        Ok((name.to_string_lossy().into_owned(), version))
    }

    pub fn render(
        &mut self,
        source_layout: HostLayout,
        source: &[u8],
        target_layout: HostLayout,
        target: &mut [u8],
        plan: &RenderPlan,
        timings: Option<&mut Timings>,
    ) -> Result<(), Failure> {
        initialize_or_reuse(&mut self.0, Software::new)?.render(
            source_layout,
            source,
            target_layout,
            target,
            plan,
            timings,
        )
    }
}

fn initialize_or_reuse<T>(
    state: &mut Option<Result<T, Failure>>,
    initialize: impl FnOnce() -> Result<T, Failure>,
) -> Result<&mut T, Failure> {
    if state.is_none() {
        let initialized = initialize();
        if let Err(error) = &initialized {
            // カーネルの互換性を含む恒久的な利用不可はセッション中に記憶する。
            // メモリ不足などの失敗は次のフレームで再試行する。
            let unavailable = error.1 == CUDA_ERROR_NO_DEVICE
                || matches!(
                    *error,
                    Failure(
                        "cuModuleLoadData",
                        CUDA_ERROR_NO_BINARY_FOR_GPU | CUDA_ERROR_UNSUPPORTED_PTX_VERSION
                    )
                )
                || (error.0 == "LoadLibraryExW(nvcuda.dll)"
                    && error.1 == ERROR_MOD_NOT_FOUND as Status)
                || (error.1 == 0 && error.0.starts_with("cu"));
            if !unavailable {
                return Err(*error);
            }
        }
        *state = Some(initialized);
    }
    state.as_mut().unwrap().as_mut().map_err(|error| *error)
}

#[derive(Clone, Copy)]
pub struct HostLayout {
    pub rect: Rect,
    pub stride: usize,
    pub upside_down: bool,
    pub format: Format,
}

impl HostLayout {
    fn packed_stride(self) -> usize {
        self.rect.width() as usize * self.format.bytes_per_pixel() as usize
    }

    fn packed_len(self, bytes: &[u8]) -> Result<usize, Failure> {
        let error = Failure("CUDA host image layout", 0);
        let width = self
            .rect
            .right
            .checked_sub(self.rect.left)
            .filter(|&n| n > 0)
            .ok_or(error)? as usize;
        let height = self
            .rect
            .bottom
            .checked_sub(self.rect.top)
            .filter(|&n| n > 0)
            .ok_or(error)? as usize;
        let pitch = width
            .checked_mul(self.format.bytes_per_pixel() as usize)
            .ok_or(error)?;
        if self.stride < pitch
            || self
                .stride
                .checked_mul(height)
                .is_none_or(|size| size > bytes.len())
        {
            return Err(error);
        }
        Ok(pitch * height)
    }

    fn image(self, address: u64) -> Result<Image, Failure> {
        let stride = self.packed_stride();
        let (address, stride) = if self.upside_down {
            (
                address + (stride * (self.rect.height() as usize - 1)) as u64,
                -(stride as i64),
            )
        } else {
            (address, stride as i64)
        };
        unsafe { Image::new(address as Handle, stride, self.rect, self.format) }
    }
}

#[derive(Default)]
pub struct Timings {
    #[cfg(feature = "benchmark")]
    pub upload_us: u128,
    #[cfg(feature = "benchmark")]
    pub kernel_us: u128,
    #[cfg(feature = "benchmark")]
    pub download_us: u128,
}

struct Software {
    // PTX をアンロードしてからコンテキストの参照を解放する。
    kernel: Kernel,
    device: Device,
}

impl Software {
    fn new() -> Result<Self, Failure> {
        let device = Device::new()?;
        let kernel = unsafe { Kernel::load(device.context as Handle, device.stream as Handle) }?;
        Ok(Self { kernel, device })
    }

    fn render(
        &mut self,
        source_layout: HostLayout,
        source: &[u8],
        target_layout: HostLayout,
        target: &mut [u8],
        plan: &RenderPlan,
        _timings: Option<&mut Timings>,
    ) -> Result<(), Failure> {
        #[cfg(feature = "benchmark")]
        let mut _timings = _timings;
        let source_size = source_layout.packed_len(source)?;
        let target_size = target_layout.packed_len(target)?;
        self.device.reserve(source_size.max(target_size))?;
        let device = &self.device;
        let stream = device.stream as Handle;
        let _current = device.driver.enter(device.context as Handle)?;
        let input = source_layout.image(device.buffers.input)?;
        let output = target_layout.image(device.buffers.output)?;

        #[cfg(feature = "benchmark")]
        let started = _timings.as_ref().map(|_| std::time::Instant::now());
        {
            let staging = unsafe {
                std::slice::from_raw_parts_mut(device.buffers.staging as *mut u8, source_size)
            };
            copy_rows(
                source,
                source_layout.stride,
                staging,
                source_layout.packed_stride(),
                source_layout.packed_stride(),
            );
        }
        let uploaded = check("cuMemcpyHtoDAsync_v2", unsafe {
            (device.api.upload)(
                device.buffers.input,
                device.buffers.staging as *const c_void,
                source_size,
                stream,
            )
        });
        let synchronized = check("cuStreamSynchronize", unsafe {
            (device.driver.sync)(stream)
        });
        #[cfg(feature = "benchmark")]
        if let (Some(started), Some(timings)) = (started, _timings.as_deref_mut()) {
            timings.upload_us = started.elapsed().as_micros();
        }
        uploaded.and(synchronized)?;

        #[cfg(feature = "benchmark")]
        let started = _timings.as_ref().map(|_| std::time::Instant::now());
        let rendered = unsafe { self.kernel.render(input, output, plan) };
        #[cfg(feature = "benchmark")]
        if let (Some(started), Some(timings)) = (started, _timings.as_deref_mut()) {
            timings.kernel_us = started.elapsed().as_micros();
        }
        rendered?;

        #[cfg(feature = "benchmark")]
        let started = _timings.as_ref().map(|_| std::time::Instant::now());
        let downloaded = check("cuMemcpyDtoHAsync_v2", unsafe {
            (device.api.download)(
                device.buffers.staging as Handle,
                device.buffers.output,
                target_size,
                stream,
            )
        });
        let synchronized = check("cuStreamSynchronize", unsafe {
            (device.driver.sync)(stream)
        });
        let completed = downloaded.and(synchronized);
        if completed.is_ok() {
            let staging = unsafe {
                std::slice::from_raw_parts(device.buffers.staging as *const u8, target_size)
            };
            copy_rows(
                staging,
                target_layout.packed_stride(),
                target,
                target_layout.stride,
                target_layout.packed_stride(),
            );
        }
        #[cfg(feature = "benchmark")]
        if let (Some(started), Some(timings)) = (started, _timings) {
            timings.download_us = started.elapsed().as_micros();
        }
        completed
    }
}

struct Device {
    driver: Driver,
    api: Api,
    ordinal: i32,
    context: usize,
    stream: usize,
    buffers: Buffers,
}

impl Device {
    fn new() -> Result<Self, Failure> {
        let driver = Driver::open()?;
        let library = &driver._library;
        let init = symbol!(library, "cuInit", Init);
        let get_device = symbol!(library, "cuDeviceGet", GetDevice);
        let retain = symbol!(library, "cuDevicePrimaryCtxRetain", Retain);
        let create_stream = symbol!(library, "cuStreamCreate", CreateStream);
        let api = Api {
            release: symbol!(library, "cuDevicePrimaryCtxRelease_v2", Release),
            destroy_stream: symbol!(library, "cuStreamDestroy_v2", Push),
            allocate_host: symbol!(library, "cuMemHostAlloc", AllocateHost),
            free_host: symbol!(library, "cuMemFreeHost", Push),
            upload: symbol!(library, "cuMemcpyHtoDAsync_v2", Upload),
            download: symbol!(library, "cuMemcpyDtoHAsync_v2", Download),
        };
        check("cuInit", unsafe { init(0) })?;
        let mut ordinal = 0;
        check("cuDeviceGet", unsafe { get_device(&mut ordinal, 0) })?;
        let mut context = null_mut();
        check("cuDevicePrimaryCtxRetain", unsafe {
            retain(&mut context, ordinal)
        })?;
        let mut device = Self {
            driver,
            api,
            ordinal,
            context: context as usize,
            stream: 0,
            buffers: Buffers::default(),
        };

        let mut stream = null_mut();
        {
            let _current = device.driver.enter(context)?;
            check("cuStreamCreate", unsafe {
                create_stream(&mut stream, STREAM_NON_BLOCKING)
            })?;
        }
        device.stream = stream as usize;
        Ok(device)
    }

    fn reserve(&mut self, size: usize) -> Result<(), Failure> {
        if self.buffers.capacity >= size {
            return Ok(());
        }
        let _current = self.driver.enter(self.context as Handle)?;
        self.buffers.release(self.driver.free, self.api.free_host);
        self.buffers = Buffers::allocate(
            size,
            self.driver.allocate,
            self.driver.free,
            self.api.allocate_host,
        )?;
        Ok(())
    }
}

#[derive(Default)]
struct Buffers {
    input: u64,
    output: u64,
    staging: usize,
    capacity: usize,
}

impl Buffers {
    fn allocate(
        size: usize,
        allocate: Allocate,
        free: Free,
        allocate_host: AllocateHost,
    ) -> Result<Self, Failure> {
        let mut buffers = Self::default();
        let result = (|| {
            check("cuMemAlloc_v2", unsafe {
                allocate(&mut buffers.input, size)
            })?;
            check("cuMemAlloc_v2", unsafe {
                allocate(&mut buffers.output, size)
            })?;
            let mut staging = null_mut();
            check("cuMemHostAlloc", unsafe {
                allocate_host(&mut staging, size, 0)
            })?;
            // Rust のスライスを作る前に、確保済みのホストメモリを初期化する。
            unsafe { staging.cast::<u8>().write_bytes(0, size) };
            buffers.staging = staging as usize;
            buffers.capacity = size;
            Ok(())
        })();
        if result.is_err() {
            buffers.release_device(free);
        }
        result.map(|()| buffers)
    }

    fn release_device(&mut self, free: Free) {
        for address in [&mut self.input, &mut self.output] {
            if *address != 0 {
                unsafe { free(std::mem::take(address)) };
            }
        }
    }

    fn release(&mut self, free: Free, free_host: Push) {
        self.release_device(free);
        if self.staging != 0 {
            unsafe { free_host(std::mem::take(&mut self.staging) as Handle) };
        }
        self.capacity = 0;
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        if self.stream != 0
            && let Ok(_current) = self.driver.enter(self.context as Handle)
        {
            unsafe { (self.driver.sync)(self.stream as Handle) };
            self.buffers.release(self.driver.free, self.api.free_host);
            unsafe { (self.api.destroy_stream)(self.stream as Handle) };
        }
        // プライマリーコンテキストを共有するライブラリーの状態はリセットしない。
        unsafe { (self.api.release)(self.ordinal) };
    }
}

fn copy_rows(
    source: &[u8],
    source_stride: usize,
    target: &mut [u8],
    target_stride: usize,
    row_size: usize,
) {
    for (source_row, target_row) in source
        .chunks_exact(source_stride)
        .zip(target.chunks_exact_mut(target_stride))
    {
        target_row[..row_size].copy_from_slice(&source_row[..row_size]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_after_a_temporary_initialization_failure() {
        let mut state = None;
        let unavailable = initialize_or_reuse(&mut state, || Err(Failure("cuModuleLoadData", 2)));
        assert!(matches!(unavailable, Err(Failure("cuModuleLoadData", 2))));
        let initialized = initialize_or_reuse(&mut state, || Ok(17)).unwrap();
        assert_eq!(*initialized, 17);
        assert_eq!(
            *initialize_or_reuse(&mut state, || panic!("already initialized")).unwrap(),
            17
        );
    }

    #[test]
    fn caches_a_missing_cuda_device() {
        let mut state: Option<Result<(), Failure>> = None;
        let unavailable = initialize_or_reuse(&mut state, || {
            Err(Failure("cuDeviceGet", CUDA_ERROR_NO_DEVICE))
        });
        assert!(matches!(
            unavailable,
            Err(Failure("cuDeviceGet", CUDA_ERROR_NO_DEVICE))
        ));
        let unavailable = initialize_or_reuse(&mut state, || panic!("no CUDA device"));
        assert!(matches!(
            unavailable,
            Err(Failure("cuDeviceGet", CUDA_ERROR_NO_DEVICE))
        ));
    }

    #[test]
    fn reuses_an_incompatible_kernel_failure_without_reloading() {
        for status in [209, 222] {
            let mut state: Option<Result<(), Failure>> = None;
            let first =
                initialize_or_reuse(&mut state, || Err(Failure("cuModuleLoadData", status)));
            assert!(matches!(first, Err(Failure("cuModuleLoadData", code)) if code == status));
            let next = initialize_or_reuse(&mut state, || panic!("do not reload incompatible PTX"));
            assert!(matches!(next, Err(Failure("cuModuleLoadData", code)) if code == status));
        }
    }

    #[test]
    fn releases_all_partial_allocations_before_returning_to_cpu() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static FAIL_AT: AtomicUsize = AtomicUsize::new(0);
        static FREED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn allocate(address: *mut u64, _: usize) -> Status {
            let call = CALLS.fetch_add(1, Relaxed) + 1;
            if call == FAIL_AT.load(Relaxed) {
                return 2;
            }
            unsafe { *address = call as u64 };
            0
        }
        unsafe extern "system" fn free(address: u64) -> Status {
            FREED.fetch_or(1 << address, Relaxed);
            0
        }
        unsafe extern "system" fn allocate_host(_: *mut Handle, _: usize, _: u32) -> Status {
            2
        }

        FAIL_AT.store(2, Relaxed);
        assert!(matches!(
            Buffers::allocate(4, allocate, free, allocate_host),
            Err(Failure("cuMemAlloc_v2", 2))
        ));
        assert_eq!(FREED.swap(0, Relaxed), 0b010);

        FAIL_AT.store(0, Relaxed);
        CALLS.store(0, Relaxed);
        assert!(matches!(
            Buffers::allocate(4, allocate, free, allocate_host),
            Err(Failure("cuMemHostAlloc", 2))
        ));
        assert_eq!(FREED.load(Relaxed), 0b110);
    }

    #[test]
    fn bottom_up_bgra_upload_retains_rows_and_download_leaves_padding() {
        let layout = HostLayout {
            rect: Rect {
                left: -2,
                top: 3,
                right: -1,
                bottom: 5,
            },
            stride: 8,
            upside_down: true,
            format: Format::PrBgra8,
        };
        let host = [
            10, 11, 12, 13, 99, 99, 99, 99, 20, 21, 22, 23, 98, 98, 98, 98,
        ];
        let mut staging = [0; 8];
        assert_eq!(layout.packed_len(&host).unwrap(), 8);
        copy_rows(&host, layout.stride, &mut staging, 4, 4);
        assert_eq!(staging, [10, 11, 12, 13, 20, 21, 22, 23]);

        let image = layout.image(0x1000).unwrap();
        assert_eq!(image.rect.top, 3);
        assert_eq!(image.address, 0x1004);
        assert_eq!(image.stride, -4);

        let mut client = [99; 16];
        copy_rows(&[5, 6, 7, 8, 1, 2, 3, 4], 4, &mut client, layout.stride, 4);
        assert_eq!(
            client,
            [5, 6, 7, 8, 99, 99, 99, 99, 1, 2, 3, 4, 99, 99, 99, 99]
        );
    }
}
