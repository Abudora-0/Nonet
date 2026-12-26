//! Draws simple SVG with Direct2D, so no SVG library has to be shipped.

use crate::customize::Picture;
use crate::icon::Icon;
use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::SHCreateMemStream;

thread_local! {
    static FACTORIES: Option<(IWICImagingFactory, ID2D1Factory)> = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .ok()
            .zip(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok())
    };
}

/// The drawing on a clear square, `side` pixels wide.
pub fn raster(svg: &[u8], side: u32) -> Option<Icon> {
    FACTORIES.with(|f| unsafe {
        let (wic, d2d) = f.as_ref()?;
        let bitmap = wic.CreateBitmap(side, side, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let target: ID2D1DeviceContext5 = d2d.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?.cast().ok()?;
        let stream = SHCreateMemStream(Some(svg))?;
        let document = target.CreateSvgDocument(&stream, D2D_SIZE_F { width: side as f32, height: side as f32 }).ok()?;
        target.BeginDraw();
        target.Clear(None);
        target.DrawSvgDocument(&document);
        target.EndDraw(None, None).ok()?;

        let mut bgra = vec![0u8; (side * side * 4) as usize];
        bitmap.CopyPixels(std::ptr::null(), side * 4, &mut bgra).ok()?;
        Some(Icon { w: side, h: side, bgra })
    })
}

/// The same drawing as a picture icons can be made from.
pub fn draw(svg: &[u8], side: u32) -> Option<Picture> {
    let i = raster(svg, side)?;
    Picture::from_rgba(i.w, i.h, &i.to_rgba())
}
