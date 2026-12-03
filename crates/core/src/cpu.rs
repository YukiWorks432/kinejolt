use crate::{Pixel, Rect, RenderPlan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Argb8,
    Argb16,
    Argb32,
    Bgra8,
    Bgra32,
}

impl Format {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Argb8 | Self::Bgra8 => 4,
            Self::Argb16 => 8,
            Self::Argb32 | Self::Bgra32 => 16,
        }
    }

    pub fn indices(self) -> [usize; 4] {
        match self {
            Self::Argb8 | Self::Argb16 | Self::Argb32 => [1, 2, 3, 0],
            Self::Bgra8 | Self::Bgra32 => [2, 1, 0, 3],
        }
    }

    fn straight(self) -> bool {
        matches!(self, Self::Bgra8 | Self::Bgra32)
    }

    fn decode(self, bytes: &[u8]) -> Pixel {
        let mut rgba = self.indices().map(|i| match self {
            Self::Argb8 | Self::Bgra8 => f32::from(bytes[i]) / 255.0,
            Self::Argb16 => {
                f32::from(u16::from_ne_bytes([bytes[i * 2], bytes[i * 2 + 1]])) / 32_768.0
            }
            Self::Argb32 | Self::Bgra32 => {
                f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
            }
        });
        if self.straight() {
            let alpha = rgba[3];
            for channel in &mut rgba[..3] {
                *channel *= alpha;
            }
        }
        rgba
    }

    fn encode(self, mut rgba: Pixel, bytes: &mut [u8]) {
        if self.straight() {
            let alpha = rgba[3];
            for channel in &mut rgba[..3] {
                *channel = if alpha > 0.0 { *channel / alpha } else { 0.0 };
            }
        }
        for (value, i) in rgba.into_iter().zip(self.indices()) {
            match self {
                Self::Argb8 | Self::Bgra8 => {
                    bytes[i] = (value.clamp(0.0, 1.0) * 255.0).round() as u8
                }
                Self::Argb16 => bytes[i * 2..i * 2 + 2].copy_from_slice(
                    &((value.clamp(0.0, 1.0) * 32_768.0).round() as u16).to_ne_bytes(),
                ),
                Self::Argb32 | Self::Bgra32 => {
                    bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_ne_bytes())
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub rect: Rect,
    pub stride: usize,
    pub upside_down: bool,
    pub format: Format,
}

impl Layout {
    pub fn buffer_len(self) -> Option<usize> {
        let width = usize::try_from(self.rect.right.checked_sub(self.rect.left)?).ok()?;
        let height = usize::try_from(self.rect.bottom.checked_sub(self.rect.top)?).ok()?;
        (self.stride >= width.checked_mul(self.format.bytes_per_pixel())?)
            .then_some(())
            .and_then(|()| self.stride.checked_mul(height))
    }

    pub fn row(self, y: i32) -> usize {
        let y = if self.upside_down {
            self.rect.bottom - 1 - y
        } else {
            y - self.rect.top
        };
        y as usize * self.stride
    }

    fn range(self, x: i32, y: i32) -> Option<std::ops::Range<usize>> {
        if !(self.rect.left..self.rect.right).contains(&x)
            || !(self.rect.top..self.rect.bottom).contains(&y)
        {
            return None;
        }
        let size = self.format.bytes_per_pixel();
        let offset = self.row(y) + (x - self.rect.left) as usize * size;
        Some(offset..offset + size)
    }
}

#[derive(Debug)]
pub enum RenderError<E> {
    InvalidLayout,
    OutOfMemory,
    Interrupted(E),
}

pub fn render<E>(
    source_layout: Layout,
    source_bytes: &[u8],
    destination: Layout,
    output_bytes: &mut [u8],
    plan: &RenderPlan,
    mut check_abort: impl FnMut() -> Result<(), E>,
) -> Result<(), RenderError<E>> {
    if source_layout
        .buffer_len()
        .is_none_or(|len| len > source_bytes.len())
        || destination
            .buffer_len()
            .is_none_or(|len| len > output_bytes.len())
    {
        return Err(RenderError::InvalidLayout);
    }
    let identity = plan.identity() && source_layout.format == destination.format;
    let pixel_size = destination.format.bytes_per_pixel();
    let read = |x, y| {
        source_layout.range(x, y).map_or([0.0; 4], |range| {
            source_layout.format.decode(&source_bytes[range])
        })
    };
    let frame = plan.frame();
    let intermediate = plan
        .blur_intermediate_bounds(destination.rect)
        .map(|rect| {
            let count = (rect.width() as usize)
                .checked_mul(rect.height() as usize)
                .ok_or(RenderError::OutOfMemory)?;
            let mut pixels = Vec::new();
            pixels
                .try_reserve_exact(count)
                .map_err(|_| RenderError::OutOfMemory)?;
            for y in rect.top..rect.bottom {
                if (y - rect.top) % 32 == 0 {
                    check_abort().map_err(RenderError::Interrupted)?;
                }
                for x in rect.left..rect.right {
                    pixels.push(frame.blur_intermediate_pixel(x, y, &read));
                }
            }
            Ok::<_, RenderError<E>>((rect, pixels))
        })
        .transpose()?;
    let intermediate = intermediate
        .as_ref()
        .map(|(rect, pixels)| (*rect, pixels.as_slice()));
    for y in destination.rect.top..destination.rect.bottom {
        if (y - destination.rect.top) % 32 == 0 {
            check_abort().map_err(RenderError::Interrupted)?;
        }
        let offset = destination.row(y);
        let row_size = destination.rect.width() as usize * pixel_size;
        for (index, pixel) in output_bytes[offset..offset + row_size]
            .chunks_exact_mut(pixel_size)
            .enumerate()
        {
            let x = destination.rect.left + index as i32;
            if identity {
                if let Some(range) = source_layout.range(x, y) {
                    pixel.copy_from_slice(&source_bytes[range]);
                } else {
                    pixel.fill(0);
                }
            } else {
                destination
                    .format
                    .encode(plan.pixel_with_blur(x, y, read, intermediate), pixel);
            }
        }
    }
    Ok(())
}
