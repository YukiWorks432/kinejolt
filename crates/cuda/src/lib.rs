#![cfg(all(windows, feature = "driver"))]
use kinejolt_core::{FramePlan, Rect, RenderPlan, Shutter, Transform};
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

type Handle = *mut c_void;
type Status = i32;
type Push = unsafe extern "system" fn(Handle) -> Status;
type Pop = unsafe extern "system" fn(*mut Handle) -> Status;
type Load = unsafe extern "system" fn(*mut Handle, *const c_void) -> Status;
type GetFunction = unsafe extern "system" fn(*mut Handle, Handle, *const i8) -> Status;
type Allocate = unsafe extern "system" fn(*mut u64, usize) -> Status;
type Free = unsafe extern "system" fn(u64) -> Status;
type Launch = unsafe extern "system" fn(
    Handle,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    Handle,
    *mut Handle,
    *mut Handle,
) -> Status;

macro_rules! symbol {
    ($library:expr, $name:literal, $ty:ty) => {{
        let pointer = unsafe {
            windows_sys::Win32::System::LibraryLoader::GetProcAddress(
                ($library).0 as Handle,
                concat!($name, "\0").as_ptr(),
            )
        }
        .ok_or(Failure($name, 0))?;
        // 各関数ポインタの ABI は CUDA Driver API の宣言と一致する。
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(pointer) }
    }};
}
pub mod software;

struct Library(usize);

impl Library {
    fn open() -> Result<Self, Failure> {
        let name: Vec<u16> = "nvcuda.dll".encode_utf16().chain([0]).collect();
        let handle =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if handle.is_null() {
            Err(Failure(
                "LoadLibraryExW(nvcuda.dll)",
                unsafe { GetLastError() } as Status,
            ))
        } else {
            Ok(Self(handle as usize))
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0 as Handle) };
    }
}

struct Driver {
    _library: Library,
    push: Push,
    pop: Pop,
    load: Load,
    get: GetFunction,
    launch: Launch,
    sync: Push,
    unload: Push,
    allocate: Allocate,
    free: Free,
}

impl Driver {
    fn open() -> Result<Self, Failure> {
        let library = Library::open()?;
        Ok(Self {
            push: symbol!(library, "cuCtxPushCurrent_v2", Push),
            pop: symbol!(library, "cuCtxPopCurrent_v2", Pop),
            load: symbol!(library, "cuModuleLoadData", Load),
            get: symbol!(library, "cuModuleGetFunction", GetFunction),
            launch: symbol!(library, "cuLaunchKernel", Launch),
            sync: symbol!(library, "cuStreamSynchronize", Push),
            unload: symbol!(library, "cuModuleUnload", Push),
            allocate: symbol!(library, "cuMemAlloc_v2", Allocate),
            free: symbol!(library, "cuMemFree_v2", Free),
            _library: library,
        })
    }

    fn enter(&self, context: Handle) -> Result<Current<'_>, Failure> {
        if context.is_null() {
            return Err(Failure("CUDA context", 0));
        }
        check("cuCtxPushCurrent_v2", unsafe { (self.push)(context) })?;
        Ok(Current(self))
    }
}

struct Current<'a>(&'a Driver);
impl Drop for Current<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.pop)(&mut null_mut()) };
    }
}

struct DeviceBuffer<'a> {
    address: u64,
    driver: &'a Driver,
}

impl Drop for DeviceBuffer<'_> {
    fn drop(&mut self) {
        unsafe { (self.driver.free)(self.address) };
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Failure(&'static str, Status);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.0, self.1)
    }
}

fn check(name: &'static str, status: Status) -> Result<(), Failure> {
    if status == 0 {
        Ok(())
    } else {
        Err(Failure(name, status))
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug)]
pub enum Format {
    AeBgraF32 = 0,
    PrBgraF32 = 1,
    PrBgraF16 = 2,
    PrBgra8 = 3,
    PrArgb8 = 4,
}

impl Format {
    fn bytes_per_pixel(self) -> u64 {
        match self {
            Self::PrBgra8 | Self::PrArgb8 => 4,
            Self::PrBgraF16 => 8,
            Self::AeBgraF32 | Self::PrBgraF32 => 16,
        }
    }
}

#[repr(C)]
pub struct Image {
    address: u64,
    stride: i64,
    rect: Rect,
    format: Format,
}

const _: () = assert!(std::mem::size_of::<Image>() == 40);
const _: () = assert!(std::mem::size_of::<FramePlan>() == 128);

#[repr(C)]
struct ShutterTransforms {
    count: u32,
    transforms: [Transform; Shutter::MAX_SAMPLES as usize],
}

const _: () = assert!(std::mem::size_of::<Transform>() == 28);
const _: () = assert!(std::mem::size_of::<ShutterTransforms>() == 900);

impl Image {
    /// # Safety
    /// バッファは指定の座標・行幅・画素形式を含む CUDA メモリで、描画完了まで有効であること。
    pub unsafe fn new(
        address: Handle,
        stride: i64,
        rect: Rect,
        format: Format,
    ) -> Result<Self, Failure> {
        let pixel_bytes = format.bytes_per_pixel();
        if rect.width() < 1
            || rect.height() < 1
            || address.is_null()
            || stride.unsigned_abs() < rect.width() as u64 * pixel_bytes
            || !stride.unsigned_abs().is_multiple_of(pixel_bytes)
        {
            return Err(Failure("CUDA frame layout", 0));
        }
        Ok(Self {
            address: address as u64,
            stride,
            rect,
            format,
        })
    }
}

pub struct Kernel {
    driver: Driver,
    context: usize,
    stream: usize,
    module: usize,
    render: [usize; 2],
    blur_first: usize,
}

impl Kernel {
    /// # Safety
    /// コンテキストとストリームは有効で、Kernel の破棄まで使用可能であること。
    pub unsafe fn load(context: Handle, stream: Handle) -> Result<Self, Failure> {
        let driver = Driver::open()?;
        let current = driver.enter(context)?;
        let ptx = include_bytes!(concat!(env!("OUT_DIR"), "/kinejolt.ptx"));
        let mut module = null_mut();
        check("cuModuleLoadData", unsafe {
            (driver.load)(&mut module, ptx.as_ptr().cast())
        })?;
        let get = |entry: &CStr| {
            let mut function = null_mut();
            check("cuModuleGetFunction", unsafe {
                (driver.get)(&mut function, module, entry.as_ptr())
            })?;
            Ok::<_, Failure>(function as usize)
        };
        let functions = (|| {
            Ok((
                [get(c"kinejolt_render_unblurred")?, get(c"kinejolt_render")?],
                get(c"kinejolt_blur_first")?,
            ))
        })();
        let (render, blur_first) = functions.inspect_err(|_| {
            unsafe { (driver.unload)(module) };
        })?;
        drop(current);
        Ok(Self {
            driver,
            context: context as usize,
            stream: stream as usize,
            module: module as usize,
            render,
            blur_first,
        })
    }

    /// # Safety
    /// 入出力はこのコンテキストの有効な領域で、CUDA 実行中のアクセスは排他すること。
    pub unsafe fn render(
        &self,
        mut input: Image,
        mut output: Image,
        plan: &RenderPlan,
    ) -> Result<(), Failure> {
        let _current = self.driver.enter(self.context as Handle)?;
        let mut frame = plan.frame();
        let transforms = plan.transforms();
        if transforms.len() > Shutter::MAX_SAMPLES as usize {
            return Err(Failure("CUDA shutter sample count", 0));
        }
        let mut shutter = ShutterTransforms {
            count: transforms.len() as u32,
            transforms: [Transform::default(); Shutter::MAX_SAMPLES as usize],
        };
        shutter.transforms[..transforms.len()].copy_from_slice(transforms);
        let mut intermediate = Image {
            address: 0,
            stride: 0,
            rect: output.rect,
            format: Format::AeBgraF32,
        };
        let _buffer = if let Some(rect) = plan.blur_intermediate_bounds(output.rect) {
            let stride = rect.width() as usize * 16;
            let size = stride
                .checked_mul(rect.height() as usize)
                .ok_or(Failure("CUDA blur buffer size", 0))?;
            let mut address = 0;
            check("cuMemAlloc_v2", unsafe {
                (self.driver.allocate)(&mut address, size)
            })?;
            intermediate.address = address;
            intermediate.rect = rect;
            intermediate.stride = stride as i64;
            Some(DeviceBuffer {
                address,
                driver: &self.driver,
            })
        } else {
            None
        };
        let launched = (|| {
            if intermediate.address != 0 {
                self.launch(
                    self.blur_first,
                    intermediate.rect,
                    &mut [
                        (&raw mut input).cast(),
                        (&raw mut intermediate).cast(),
                        (&raw mut frame).cast(),
                    ],
                )?;
            }
            let mut identity = u32::from(plan.identity());
            let has_blur = frame.blur != [0.0; 4];
            self.launch(
                self.render[usize::from(has_blur)],
                output.rect,
                &mut [
                    (&raw mut input).cast(),
                    (&raw mut output).cast(),
                    (&raw mut frame).cast(),
                    (&raw mut identity).cast(),
                    (&raw mut intermediate).cast(),
                    (&raw mut shutter).cast(),
                ],
            )
        })();
        // 途中で起動に失敗しても、同じストリームの作業を終えてから中間面を解放する。
        let synchronized = check("cuStreamSynchronize", unsafe {
            (self.driver.sync)(self.stream as Handle)
        });
        launched.and(synchronized)
    }

    fn launch(&self, function: usize, rect: Rect, args: &mut [Handle]) -> Result<(), Failure> {
        check("cuLaunchKernel", unsafe {
            (self.driver.launch)(
                function as Handle,
                (rect.width() as u32).div_ceil(16),
                (rect.height() as u32).div_ceil(16),
                1,
                16,
                16,
                1,
                0,
                self.stream as Handle,
                args.as_mut_ptr(),
                null::<c_void>().cast_mut().cast(),
            )
        })
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        if let Ok(_current) = self.driver.enter(self.context as Handle) {
            unsafe { (self.driver.unload)(self.module as Handle) };
        }
    }
}
