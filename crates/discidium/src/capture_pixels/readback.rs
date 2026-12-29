use std::cell::Cell;
use std::time::Duration;

use discidium_video::Picture;
use rune::compose::DeviceKey;
use rune::native_surface::{SurfaceDraw, SurfaceRenderer};
use rune::render::{OFFSCREEN_FORMAT, live_surface_gpu};
use rune::{Gpu, NativeSurface, VideoFrame, gpu};

thread_local! {
    static CACHE: Cell<Option<Box<Readback>>> = const { Cell::new(None) };
}

pub(super) fn picture(frame: &VideoFrame) -> Result<Option<Picture>, String> {
    let gpu = live_surface_gpu().ok_or_else(|| {
        format!(
            "Rune needs an active GPU to read {:?} capture frames",
            frame.format()
        )
    })?;
    let size = frame.display_size();
    let mut readback = match CACHE
        .take()
        .filter(|cached| cached.device == gpu.device_key)
    {
        Some(mut cached) => {
            if cached.target.size != size {
                cached.target = Target::new(&gpu.device, size)?;
            }
            cached
        }
        None => Box::new(Readback {
            device: gpu.device_key,
            renderer: SurfaceRenderer::new(&gpu.device, OFFSCREEN_FORMAT),
            target: Target::new(&gpu.device, size)?,
        }),
    };
    let result = readback.read(&gpu, frame)?;
    CACHE.set(Some(readback));
    Ok(result)
}

struct Readback {
    device: DeviceKey,
    renderer: SurfaceRenderer,
    target: Target,
}

struct Target {
    size: [u32; 2],
    stride: u32,
    texture: gpu::Texture,
    buffer: gpu::Buffer,
}

impl Target {
    fn new(device: &gpu::Device, size: [u32; 2]) -> Result<Self, String> {
        let [width, height] = size;
        let limits = device.limits();
        if width.max(height) > limits.max_texture_dimension_2d {
            return Err("The captured image exceeds the GPU texture size limit".into());
        }
        let stride = (width * 4).next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = u64::from(stride) * u64::from(height);
        if bytes > limits.max_buffer_size {
            return Err("The captured image exceeds the GPU buffer size limit".into());
        }
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("capture"),
            size: gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("capture readback"),
            size: bytes,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Self {
            size,
            stride,
            texture,
            buffer,
        })
    }
}

impl Readback {
    fn read(&mut self, gpu: &Gpu, frame: &VideoFrame) -> Result<Option<Picture>, String> {
        let Target {
            size,
            stride,
            texture,
            buffer,
        } = &self.target;
        let [width, height] = *size;
        let snapshot = NativeSurface::new();
        snapshot.push_video_frame(frame);
        let draw = SurfaceDraw::new(snapshot, [0.0, 0.0, width as f32, height as f32]);
        self.renderer.prepare(
            &gpu.device,
            &gpu.queue,
            std::slice::from_ref(&draw),
            (width, height),
        );
        if let Some(error) = draw.surface.last_error() {
            return Err(error);
        }
        if self.renderer.is_empty() {
            return Ok(None);
        }

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.renderer.encode_waits(&mut encoder);
        {
            let view = texture.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                        store: gpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.renderer.draw(&mut pass, 0);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            gpu::TexelCopyBufferInfo {
                buffer,
                layout: gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(*stride),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        encoder.map_buffer_on_submit(buffer, gpu::MapMode::Read, .., |_| {});
        let index = self.renderer.submit(&gpu.queue, encoder);
        let wait = gpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(2)),
        };
        gpu::health::poll(&gpu.device, wait).map_err(|error| error.to_string())?;
        let rgba = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|error| error.to_string())?;
        let picture = super::rgb::<false>(*size, &rgba, super::length(*stride)?);
        drop(rgba);
        buffer.unmap();
        picture.map(Some)
    }
}
