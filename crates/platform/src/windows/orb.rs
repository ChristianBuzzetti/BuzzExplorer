// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Pictures of `BuzzAgent`'s orb, drawn by the graphics card on a device of their own, so that
//! nothing of the windows waits for them.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::{Error, Result};

use crate::orb::{Backdrop, Look, Moment};

/// `orb/orb.hlsl`, compiled: it takes seconds, so it is kept that way. After a change of the
/// source, `ORB_COMPILE=1 cargo test -p arke-platform compiled_shaders` makes them anew.
const WHOLE: &[u8] = include_bytes!("orb/lienzo.cso");
const ORB: &[u8] = include_bytes!("orb/orbe.cso");
const BACKDROP: &[u8] = include_bytes!("orb/telon.cso");
/// The largest side of a picture.
const LARGEST: u32 = 4096;

/// The `cbuffer` of the source, twelve rows of four.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Values([[f32; 4]; 12]);

fn color(rgb: u32, fourth: f32) -> [f32; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    let part = |v: u8| f32::from(v) / 255.;
    [part(r), part(g), part(b), fourth]
}

/// Where a picture of some size is drawn, and read from.
struct Canvas {
    size: (u32, u32),
    drawn: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    read: ID3D11Texture2D,
}

/// Draws the orb.
pub struct Painter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    whole: ID3D11VertexShader,
    orb: ID3D11PixelShader,
    backdrop: ID3D11PixelShader,
    values: ID3D11Buffer,
    canvas: Option<Canvas>,
}

fn device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: the out pointers are valid locals.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ]),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )
    }?;
    device.zip(context).ok_or_else(Error::from_thread)
}

impl Painter {
    /// On the graphics card, or on the processor where there is none. Takes a while: it is to be
    /// made on the thread that draws.
    pub fn new() -> Result<Self> {
        let (device, context) =
            device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?;
        let (mut a, mut b, mut c, mut values) = (None, None, None, None);
        let room = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Values>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        // SAFETY: a whole compiled shader and a valid out pointer.
        unsafe { device.CreateVertexShader(WHOLE, None, Some(&raw mut a)) }?;
        // SAFETY: as above.
        unsafe { device.CreatePixelShader(ORB, None, Some(&raw mut b)) }?;
        // SAFETY: as above.
        unsafe { device.CreatePixelShader(BACKDROP, None, Some(&raw mut c)) }?;
        // SAFETY: a valid description and out pointer.
        unsafe { device.CreateBuffer(&raw const room, None, Some(&raw mut values)) }?;
        let missing = Error::from_thread;
        Ok(Self {
            whole: a.ok_or_else(missing)?,
            orb: b.ok_or_else(missing)?,
            backdrop: c.ok_or_else(missing)?,
            values: values.ok_or_else(missing)?,
            device,
            context,
            canvas: None,
        })
    }

    /// The orb, `side` pixels wide and high: blue, green, red and opacity of each, not
    /// premultiplied.
    pub fn orb(&mut self, side: u32, look: &Look, now: &Moment) -> Result<Vec<u8>> {
        let [x0, x1, x2, y0, y1, y2, z0, z1, z2] = now.facing;
        let mut values = Values::default();
        values.0[..10].copy_from_slice(&[
            [
                now.time,
                now.voice,
                f32::from(u8::from(look.light)),
                f32::from(look.design),
            ],
            color(look.surface, f32::from(look.pointer)),
            color(look.main, 0.),
            color(look.reflex, 0.),
            now.pointer,
            look.body.map_or([0.; 4], |body| color(body, 1.)),
            [now.gaze[0], now.gaze[1], 0., 0.],
            [x0, x1, x2, 0.],
            [y0, y1, y2, 0.],
            [z0, z1, z2, 0.],
        ]);
        self.paint((side, side), &self.orb.clone(), &values)
    }

    /// What is behind it, the same way.
    pub fn backdrop(&mut self, of: &Backdrop) -> Result<Vec<u8>> {
        let mut values = Values::default();
        values.0[1] = color(of.surface, 0.);
        values.0[2] = color(of.main, 0.);
        values.0[3] = color(of.reflex, 0.);
        #[expect(clippy::cast_precision_loss, reason = "sides of a picture")]
        let side = |v: u32| v as f32;
        values.0[10] = [
            f32::from(of.kind),
            side(of.width),
            side(of.height),
            of.scale.max(0.1),
        ];
        values.0[11] = if of.sample {
            [0.50, 0.42, 0.40, 0.]
        } else {
            [0.22, 0.18, 0.13, 1.]
        };
        self.paint((of.width, of.height), &self.backdrop.clone(), &values)
    }

    fn canvas(&mut self, size: (u32, u32)) -> Result<()> {
        if self.canvas.as_ref().is_some_and(|c| c.size == size) {
            return Ok(());
        }
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let (mut drawn, mut view, mut read) = (None, None, None);
        let device = &self.device;
        // SAFETY: a valid description and out pointer.
        unsafe { device.CreateTexture2D(&raw const desc, None, Some(&raw mut drawn)) }?;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        // SAFETY: as above.
        unsafe { device.CreateTexture2D(&raw const desc, None, Some(&raw mut read)) }?;
        let drawn = drawn.ok_or_else(Error::from_thread)?;
        // SAFETY: a texture made to be drawn on.
        unsafe {
            self.device
                .CreateRenderTargetView(&drawn, None, Some(&raw mut view))
        }?;
        self.canvas = Some(Canvas {
            size,
            drawn,
            view: view.ok_or_else(Error::from_thread)?,
            read: read.ok_or_else(Error::from_thread)?,
        });
        Ok(())
    }

    fn paint(
        &mut self,
        size: (u32, u32),
        with: &ID3D11PixelShader,
        values: &Values,
    ) -> Result<Vec<u8>> {
        let size = (size.0.clamp(1, LARGEST), size.1.clamp(1, LARGEST));
        self.canvas(size)?;
        let canvas = self.canvas.as_ref().ok_or_else(Error::from_thread)?;
        let context = &self.context;
        #[expect(clippy::cast_precision_loss, reason = "sides of a picture")]
        let port = D3D11_VIEWPORT {
            Width: size.0 as f32,
            Height: size.1 as f32,
            MaxDepth: 1.,
            ..Default::default()
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let from = std::ptr::from_ref(values).cast();
        // SAFETY: the buffer is as large as `values`, which outlives the call.
        unsafe { context.UpdateSubresource(&self.values, 0, None, from, 0, 0) };
        // What follows is all of this device, and the context holds on to what it is given.
        // SAFETY: a view of this device.
        unsafe { context.OMSetRenderTargets(Some(&[Some(canvas.view.clone())]), None) };
        // SAFETY: one whole viewport.
        unsafe { context.RSSetViewports(Some(&[port])) };
        // SAFETY: takes no pointer.
        unsafe { context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST) };
        // SAFETY: a shader of this device.
        unsafe { context.VSSetShader(&self.whole, None) };
        // SAFETY: a shader of this device.
        unsafe { context.PSSetShader(with, None) };
        // SAFETY: a buffer of this device.
        unsafe { context.PSSetConstantBuffers(0, Some(&[Some(self.values.clone())])) };
        // SAFETY: all it needs is set above.
        unsafe { context.Draw(3, 0) };
        // SAFETY: two textures of one size and format.
        unsafe { context.CopyResource(&canvas.read, &canvas.drawn) };
        // SAFETY: a texture to be read, and a valid out pointer; unmapped below.
        unsafe { context.Map(&canvas.read, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped)) }?;
        let row = size.0 as usize * 4;
        let mut pixels = Vec::with_capacity(row * size.1 as usize);
        for y in 0..size.1 as usize {
            // SAFETY: the mapped texture has this many rows, `RowPitch` apart.
            let start = unsafe { mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize) };
            // SAFETY: each is at least `row` long.
            let line = unsafe { std::slice::from_raw_parts(start, row) };
            pixels.extend_from_slice(line);
        }
        // SAFETY: mapped above, and nothing of it is kept.
        unsafe { context.Unmap(&canvas.read, 0) };
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{HRESULT, PCSTR, s, w};

    use super::*;

    const SOURCE: &str = include_str!("orb/orb.hlsl");
    /// What the source was when the shaders were compiled ([`mark`]).
    const COMPILED: &str = include_str!("orb/compiled.txt");

    /// Tells one text of the source from another, whatever ends its lines (FNV-1a).
    fn mark(source: &str) -> String {
        let hash = source
            .bytes()
            .filter(|b| *b != b'\r')
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| {
                (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            });
        format!("{hash:016x}")
    }

    /// The shaders are the source's. With `ORB_COMPILE` they are made anew.
    #[test]
    fn compiled_shaders_are_of_this_source() {
        if std::env::var_os("ORB_COMPILE").is_none() {
            assert_eq!(
                COMPILED.trim(),
                mark(SOURCE),
                "orb.hlsl changed: run this test with ORB_COMPILE=1"
            );
            return;
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/windows/orb");
        let compile = compiler().unwrap();
        for (name, entry, target) in [
            ("lienzo", s!("lienzo"), s!("vs_4_0")),
            ("orbe", s!("orbe"), s!("ps_4_0")),
            ("telon", s!("telon"), s!("ps_4_0")),
        ] {
            let made = compiled(compile, entry, target).unwrap();
            std::fs::write(folder.join(format!("{name}.cso")), bytes(&made)).unwrap();
        }
        std::fs::write(folder.join("compiled.txt"), format!("{}\n", mark(SOURCE))).unwrap();
    }

    /// `D3DCompile`, of the compiler every Windows has.
    type Compile = unsafe extern "system" fn(
        *const c_void,
        usize,
        PCSTR,
        *const c_void,
        *const c_void,
        PCSTR,
        PCSTR,
        u32,
        u32,
        *mut Option<ID3DBlob>,
        *mut Option<ID3DBlob>,
    ) -> HRESULT;

    fn compiler() -> Result<Compile> {
        // SAFETY: a library of the system's own folder, by name; it stays loaded.
        let library = unsafe {
            LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        }?;
        // SAFETY: the library is loaded.
        let found =
            unsafe { GetProcAddress(library, s!("D3DCompile")) }.ok_or_else(Error::from_thread)?;
        // SAFETY: `D3DCompile` has this signature (d3dcompiler.h).
        Ok(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(found) })
    }

    fn bytes(blob: &ID3DBlob) -> &[u8] {
        // SAFETY: a blob.
        let start = unsafe { blob.GetBufferPointer() }.cast::<u8>();
        // SAFETY: a blob.
        let length = unsafe { blob.GetBufferSize() };
        // SAFETY: the blob's own, alive as long as it is.
        unsafe { std::slice::from_raw_parts(start, length) }
    }

    fn compiled(compile: Compile, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
        let (mut code, mut said) = (None, None);
        // SAFETY: the source's pointer and length, names that end in zero, no includes nor macros,
        // and two valid out pointers.
        let done = unsafe {
            compile(
                SOURCE.as_ptr().cast(),
                SOURCE.len(),
                PCSTR::null(),
                std::ptr::null(),
                std::ptr::null(),
                entry,
                target,
                0,
                0,
                &raw mut code,
                &raw mut said,
            )
        };
        if done.is_err()
            && let Some(said) = said
        {
            log::warn!(
                "the orb's shader: {}",
                String::from_utf8_lossy(bytes(&said))
            );
        }
        done.ok()?;
        code.ok_or_else(Error::from_thread)
    }

    /// Every design and background draws something of its own. `ORB_SHEET` names a folder to
    /// look at them in.
    #[test]
    fn each_design_and_background_is_its_own() {
        let mut painter = Painter::new().unwrap();
        let sheet = std::env::var_os("ORB_SHEET").map(std::path::PathBuf::from);
        let keep = |name: String, pixels: &[u8], w: u32, h: u32| {
            let Some(folder) = &sheet else { return };
            let mut rgba = pixels.to_vec();
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            image::save_buffer(folder.join(name), &rgba, w, h, image::ColorType::Rgba8).unwrap();
        };
        let look = Look {
            design: 0,
            light: false,
            surface: 0x0e_1015,
            main: 0xa7_8bfa,
            reflex: 0x10_b981,
            body: None,
            pointer: 2,
        };
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for design in 0..12 {
            let now = Moment {
                time: 3.,
                voice: 0.25,
                ..Moment::default()
            };
            let drawn = painter.orb(260, &Look { design, ..look }, &now).unwrap();
            assert_eq!(drawn.len(), 260 * 260 * 4);
            assert_eq!(drawn[3], 0, "clear in the corner");

            assert!(!seen.contains(&drawn), "{design} is like another");
            keep(format!("orb-{design}.png"), &drawn, 260, 260);
            seen.push(drawn);
        }
        for kind in 0..10 {
            let backdrop = Backdrop {
                kind,
                width: 320,
                height: 240,
                scale: 1.,
                surface: look.surface,
                main: look.main,
                reflex: look.reflex,
                sample: true,
            };
            let drawn = painter.backdrop(&backdrop).unwrap();
            assert!(!seen.contains(&drawn), "{kind} is like another");
            keep(format!("back-{kind}.png"), &drawn, 320, 240);
            seen.push(drawn);
        }
    }
}
