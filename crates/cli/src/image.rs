use crate::Result;
use kinejolt_core::{
    Rect,
    cpu::{Format, Layout},
};
use png::{BitDepth, ColorType, Transformations};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

pub struct Frame {
    pub layout: Layout,
    pub bytes: Vec<u8>,
}

impl Frame {
    fn new(width: u32, height: u32, format: Format) -> Result<Self> {
        let rect = Rect {
            left: 0,
            top: 0,
            right: i32::try_from(width)?,
            bottom: i32::try_from(height)?,
        };
        if width == 0 || height == 0 {
            return Err("画像の幅と高さが必要です".into());
        }
        let stride = usize::try_from(width)?
            .checked_mul(format.bytes_per_pixel())
            .ok_or("画像の行が大きすぎます")?;
        let layout = Layout {
            rect,
            stride,
            upside_down: false,
            format,
        };
        let count = layout.buffer_len().ok_or("画像が大きすぎます")?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(count)?;
        bytes.resize(count, 0);
        Ok(Self { layout, bytes })
    }

    pub fn rect(&self) -> Rect {
        self.layout.rect
    }

    pub fn empty_like(&self) -> Result<Self> {
        Self::new(
            self.rect().width() as u32,
            self.rect().height() as u32,
            self.layout.format,
        )
    }

    pub fn chart(width: u32, height: u32, format: Format) -> Result<Self> {
        let mut frame = Self::new(width, height, format)?;
        for (index, pixel) in frame
            .bytes
            .chunks_exact_mut(format.bytes_per_pixel())
            .enumerate()
        {
            let x = index % width as usize;
            let y = index / width as usize;
            let line = x.is_multiple_of(31) || y.is_multiple_of(29);
            let blue = if line { 255 } else { 64 };
            let alpha = [0, 96, 192, 255][(x / 23 + y / 37) % 4];
            let bgra = [blue, (y % 256) as u8, (x % 256) as u8, alpha];
            store_pixel(pixel, bgra);
            if format == Format::Bgra32 && line {
                pixel[..4].copy_from_slice(&1.25f32.to_ne_bytes());
                pixel[8..12].copy_from_slice(&(-0.125f32).to_ne_bytes());
            }
        }
        Ok(frame)
    }

    pub fn read_png(path: &Path, format: Format) -> Result<Self> {
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        if reader.info().animation_control.is_some() {
            return Err("静止 PNG を指定してください".into());
        }
        let len = reader.output_buffer_size().ok_or("PNG が大きすぎます")?;
        let mut data = Vec::new();
        data.try_reserve_exact(len)?;
        data.resize(len, 0);
        let info = reader.next_frame(&mut data)?;
        reader.finish()?;
        let mut frame = Self::new(info.width, info.height, format)?;
        for (source, pixel) in data[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .zip(frame.bytes.chunks_exact_mut(format.bytes_per_pixel()))
        {
            let bgra = match info.color_type {
                ColorType::Grayscale => [source[0], source[0], source[0], 255],
                ColorType::GrayscaleAlpha => [source[0], source[0], source[0], source[1]],
                ColorType::Rgb => [source[2], source[1], source[0], 255],
                ColorType::Rgba => [source[2], source[1], source[0], source[3]],
                ColorType::Indexed => return Err("PNG のパレットを展開できませんでした".into()),
            };
            store_pixel(pixel, bgra);
        }
        Ok(frame)
    }

    pub fn write_png(mut self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(path)?),
            self.rect().width() as u32,
            self.rect().height() as u32,
        );
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        for pixel in self.bytes.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        writer.write_image_data(&self.bytes)?;
        writer.finish()?;
        Ok(())
    }
}

fn store_pixel(pixel: &mut [u8], bgra: [u8; 4]) {
    if pixel.len() == 4 {
        pixel.copy_from_slice(&bgra);
    } else {
        for (component, value) in pixel.as_chunks_mut::<4>().0.iter_mut().zip(bgra) {
            *component = (f32::from(value) / 255.0).to_ne_bytes();
        }
    }
}

pub fn size(value: &str) -> std::result::Result<(u32, u32), String> {
    let (width, height) = value
        .split_once('x')
        .ok_or("解像度を WIDTHxHEIGHT で指定してください")?;
    let parse = |value: &str| {
        value
            .parse::<std::num::NonZeroU32>()
            .map(std::num::NonZeroU32::get)
    };
    match (parse(width), parse(height)) {
        (Ok(w), Ok(h)) => Ok((w, h)),
        _ => Err("幅と高さは正の整数で指定してください".into()),
    }
}
