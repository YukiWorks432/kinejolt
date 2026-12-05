use super::{Driver, Failure, Format, Handle, Image, Kernel, Push, Status, check};
use kinejolt_core::{Rect, RenderPlan};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, OnceLock};

type Init = unsafe extern "system" fn(u32) -> Status;
type GetDevice = unsafe extern "system" fn(*mut i32, i32) -> Status;
type Retain = unsafe extern "system" fn(*mut Handle, i32) -> Status;
type Release = unsafe extern "system" fn(i32) -> Status;
type CreateStream = unsafe extern "system" fn(*mut Handle, u32) -> Status;
type AllocateHost = unsafe extern "system" fn(*mut Handle, usize, u32) -> Status;
type Upload = unsafe extern "system" fn(u64, *const c_void, usize, Handle) -> Status;
type Download = unsafe extern "system" fn(Handle, u64, usize, Handle) -> Status;
const STREAM_NON_BLOCKING: u32 = 1;

struct Api {
    release: Release,
    destroy_stream: Push,
    allocate_host: AllocateHost,
    free_host: Push,
    upload: Upload,
    download: Download,
}

// Adobe の global_data に保持し、CPU 描画を処理するときだけ初期化する。
#[derive(Default)]
pub(crate) struct Renderer(OnceLock<Result<Mutex<Software>, Failure>>);

impl Renderer {
    pub(crate) fn lock(&self) -> Result<MutexGuard<'_, Software>, Failure> {
        self.0
            .get_or_init(|| Software::new().map(Mutex::new))
            .as_ref()
            .map_err(|error| *error)?
            .lock()
            .map_err(|_| Failure("CUDA software renderer lock", 0))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct HostLayout {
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
        let height = self.rect.height() as usize;
        let pitch = self.packed_stride();
        if self.rect.width() <= 0
            || self.rect.height() <= 0
            || self.stride < pitch
            || self
                .stride
                .checked_mul(height)
                .is_none_or(|size| size > bytes.len())
        {
            return Err(Failure("CUDA host image layout", 0));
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
        Image::new(address as Handle, stride, self.rect, self.format)
    }
}

#[derive(Default)]
pub(crate) struct Timings {
    #[cfg(feature = "benchmark")]
    pub upload_us: u128,
    #[cfg(feature = "benchmark")]
    pub kernel_us: u128,
    #[cfg(feature = "benchmark")]
    pub download_us: u128,
}

pub(crate) struct Software {
    // PTX をアンロードしてからコンテキストの参照を解放する。
    kernel: Kernel,
    device: Device,
}

impl Software {
    fn new() -> Result<Self, Failure> {
        let device = Device::new()?;
        let kernel = Kernel::load(device.context as Handle, device.stream as Handle)?;
        Ok(Self { kernel, device })
    }

    pub(crate) fn render(
        &mut self,
        source_layout: HostLayout,
        source: &[u8],
        target_layout: HostLayout,
        target: &mut [u8],
        plan: &RenderPlan,
        _timings: &mut Timings,
    ) -> Result<(), Failure> {
        let source_size = source_layout.packed_len(source)?;
        let target_size = target_layout.packed_len(target)?;
        self.device.reserve(source_size.max(target_size))?;
        let device = &self.device;
        let stream = device.stream as Handle;
        let _current = device.driver.enter(device.context as Handle)?;
        let input = source_layout.image(device.input)?;
        let output = target_layout.image(device.output)?;

        #[cfg(feature = "benchmark")]
        let started = std::time::Instant::now();
        {
            let staging =
                unsafe { std::slice::from_raw_parts_mut(device.staging as *mut u8, source_size) };
            copy_rows(
                source,
                source_layout.stride,
                staging,
                source_layout.packed_stride(),
                source_layout.packed_stride(),
                source_layout.rect.height() as usize,
            );
        }
        let uploaded = check("cuMemcpyHtoDAsync_v2", unsafe {
            (device.api.upload)(
                device.input,
                device.staging as *const c_void,
                source_size,
                stream,
            )
        });
        let synchronized = check("cuStreamSynchronize", unsafe {
            (device.driver.sync)(stream)
        });
        #[cfg(feature = "benchmark")]
        {
            _timings.upload_us = started.elapsed().as_micros();
        }
        uploaded.and(synchronized)?;

        #[cfg(feature = "benchmark")]
        let started = std::time::Instant::now();
        let rendered = self.kernel.render(input, output, plan);
        #[cfg(feature = "benchmark")]
        {
            _timings.kernel_us = started.elapsed().as_micros();
        }
        rendered?;

        #[cfg(feature = "benchmark")]
        let started = std::time::Instant::now();
        let downloaded = check("cuMemcpyDtoHAsync_v2", unsafe {
            (device.api.download)(device.staging as Handle, device.output, target_size, stream)
        });
        let synchronized = check("cuStreamSynchronize", unsafe {
            (device.driver.sync)(stream)
        });
        let completed = downloaded.and(synchronized);
        if completed.is_ok() {
            let staging =
                unsafe { std::slice::from_raw_parts(device.staging as *const u8, target_size) };
            copy_rows(
                staging,
                target_layout.packed_stride(),
                target,
                target_layout.stride,
                target_layout.packed_stride(),
                target_layout.rect.height() as usize,
            );
        }
        #[cfg(feature = "benchmark")]
        {
            _timings.download_us = started.elapsed().as_micros();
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
    input: u64,
    output: u64,
    staging: usize,
    capacity: usize,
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
            input: 0,
            output: 0,
            staging: 0,
            capacity: 0,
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
        if self.capacity >= size {
            return Ok(());
        }
        let _current = self.driver.enter(self.context as Handle)?;
        Self::free_buffers(
            &self.driver,
            &self.api,
            &mut self.input,
            &mut self.output,
            &mut self.staging,
        );
        self.capacity = 0;
        check("cuMemAlloc_v2", unsafe {
            (self.driver.allocate)(&mut self.input, size)
        })?;
        check("cuMemAlloc_v2", unsafe {
            (self.driver.allocate)(&mut self.output, size)
        })?;
        let mut staging = null_mut();
        check("cuMemHostAlloc", unsafe {
            (self.api.allocate_host)(&mut staging, size, 0)
        })?;
        // Rust のスライスを作る前に、確保済みのホストメモリを初期化する。
        unsafe { staging.cast::<u8>().write_bytes(0, size) };
        self.staging = staging as usize;
        self.capacity = size;
        Ok(())
    }

    fn free_buffers(
        driver: &Driver,
        api: &Api,
        input: &mut u64,
        output: &mut u64,
        staging: &mut usize,
    ) {
        for address in [input, output] {
            if *address != 0 {
                unsafe { (driver.free)(std::mem::take(address)) };
            }
        }
        if *staging != 0 {
            unsafe { (api.free_host)(std::mem::take(staging) as Handle) };
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        if self.stream != 0
            && let Ok(_current) = self.driver.enter(self.context as Handle)
        {
            unsafe { (self.driver.sync)(self.stream as Handle) };
            Self::free_buffers(
                &self.driver,
                &self.api,
                &mut self.input,
                &mut self.output,
                &mut self.staging,
            );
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
    height: usize,
) {
    for (source_row, target_row) in source
        .chunks_exact(source_stride)
        .zip(target.chunks_exact_mut(target_stride))
        .take(height)
    {
        target_row[..row_size].copy_from_slice(&source_row[..row_size]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        copy_rows(&host, layout.stride, &mut staging, 4, 4, 2);
        assert_eq!(staging, [10, 11, 12, 13, 20, 21, 22, 23]);

        let image = layout.image(0x1000).unwrap();
        assert_eq!(image.rect.top, 3);
        assert_eq!(image.address, 0x1004);
        assert_eq!(image.stride, -4);

        let mut client = [99; 16];
        copy_rows(
            &[5, 6, 7, 8, 1, 2, 3, 4],
            4,
            &mut client,
            layout.stride,
            4,
            2,
        );
        assert_eq!(
            client,
            [5, 6, 7, 8, 99, 99, 99, 99, 1, 2, 3, 4, 99, 99, 99, 99]
        );
    }
}
