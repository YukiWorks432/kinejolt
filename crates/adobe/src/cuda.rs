use crate::ae;
use kinejolt_core::{FramePlan, Rect};
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

type Handle = *mut c_void;
type Status = i32;
type Push = unsafe extern "system" fn(Handle) -> Status;
type Pop = unsafe extern "system" fn(*mut Handle) -> Status;
type Load = unsafe extern "system" fn(*mut Handle, *const c_void) -> Status;
type GetFunction = unsafe extern "system" fn(*mut Handle, Handle, *const i8) -> Status;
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

struct Library(usize);

impl Library {
    fn open() -> Result<Self, Failure> {
        let name: Vec<u16> = "nvcuda.dll".encode_utf16().chain([0]).collect();
        let handle =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if handle.is_null() {
            Err(Failure("LoadLibraryExW(nvcuda.dll)", 0))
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
}

impl Driver {
    fn open() -> Result<Self, Failure> {
        let library = Library::open()?;
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {{
                let pointer =
                    unsafe { GetProcAddress(library.0 as Handle, concat!($name, "\0").as_ptr()) }
                        .ok_or(Failure($name, 0))?;
                // 各関数ポインタの ABI は CUDA Driver API の宣言と一致する。
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(pointer) }
            }};
        }
        Ok(Self {
            push: symbol!("cuCtxPushCurrent_v2", Push),
            pop: symbol!("cuCtxPopCurrent_v2", Pop),
            load: symbol!("cuModuleLoadData", Load),
            get: symbol!("cuModuleGetFunction", GetFunction),
            launch: symbol!("cuLaunchKernel", Launch),
            sync: symbol!("cuStreamSynchronize", Push),
            unload: symbol!("cuModuleUnload", Push),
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

#[derive(Debug)]
pub(crate) struct Failure(&'static str, Status);

impl Failure {
    pub(crate) fn report(&self) {
        ae::log::warn!("Kinejolt CUDA: {} ({})", self.0, self.1);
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
#[derive(Clone, Copy)]
pub(crate) enum Format {
    AeBgraF32 = 0,
    PrBgraF32 = 1,
    PrBgraF16 = 2,
}

#[repr(C)]
pub(crate) struct Image {
    address: u64,
    stride: i64,
    rect: Rect,
    format: Format,
    bottom_up: u32,
}

const _: () = assert!(std::mem::size_of::<Image>() == 40);
const _: () = assert!(std::mem::size_of::<FramePlan>() == 128);

impl Image {
    pub(crate) fn new(
        address: Handle,
        stride: i64,
        rect: Rect,
        format: Format,
    ) -> Result<Self, Failure> {
        let pixel_bytes = match format {
            Format::PrBgraF16 => 8,
            _ => 16,
        };
        if rect.width() < 1
            || rect.height() < 1
            || address.is_null()
            || stride.unsigned_abs() < rect.width() as u64 * pixel_bytes
            || !stride.unsigned_abs().is_multiple_of(pixel_bytes)
        {
            return Err(Failure("CUDA frame layout", 0));
        }
        let bottom_up = u32::from(!matches!(format, Format::AeBgraF32));
        Ok(Self {
            address: address as u64,
            stride,
            rect,
            format,
            bottom_up,
        })
    }
}

pub(crate) struct Kernel {
    driver: Driver,
    context: usize,
    stream: usize,
    module: usize,
    function: usize,
}

impl Kernel {
    pub(crate) fn load(context: Handle, stream: Handle) -> Result<Self, Failure> {
        let driver = Driver::open()?;
        let current = driver.enter(context)?;
        let ptx = include_bytes!(concat!(env!("OUT_DIR"), "/kinejolt.ptx"));
        let mut module = null_mut();
        check("cuModuleLoadData", unsafe {
            (driver.load)(&mut module, ptx.as_ptr().cast())
        })?;
        let mut function = null_mut();
        let entry: &CStr = c"kinejolt_render";
        if let Err(error) = check("cuModuleGetFunction", unsafe {
            (driver.get)(&mut function, module, entry.as_ptr())
        }) {
            unsafe { (driver.unload)(module) };
            return Err(error);
        }
        drop(current);
        Ok(Self {
            driver,
            context: context as usize,
            stream: stream as usize,
            module: module as usize,
            function: function as usize,
        })
    }

    pub(crate) fn render(
        &self,
        mut input: Image,
        mut output: Image,
        mut plan: FramePlan,
    ) -> Result<(), Failure> {
        let _current = self.driver.enter(self.context as Handle)?;
        let mut identity = u32::from(plan.identity());
        let mut args = [
            (&raw mut input).cast(),
            (&raw mut output).cast(),
            (&raw mut plan).cast(),
            (&raw mut identity).cast(),
        ];
        let width = output.rect.width() as u32;
        let height = output.rect.height() as u32;
        check("cuLaunchKernel", unsafe {
            (self.driver.launch)(
                self.function as Handle,
                width.div_ceil(16),
                height.div_ceil(16),
                1,
                16,
                16,
                1,
                0,
                self.stream as Handle,
                args.as_mut_ptr(),
                null::<c_void>().cast_mut().cast(),
            )
        })?;
        // 出力をホストへ返す前に、このストリームの描画結果と実行時エラーを確定する。
        check("cuStreamSynchronize", unsafe {
            (self.driver.sync)(self.stream as Handle)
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
