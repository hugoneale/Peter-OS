//! Takes pictures of the pages. They are drawn by the graphics card in a place
//! that is never on the screen, and Windows hands over each picture that differs.

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    UI::Composition::Visual,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC}, IDXGIDevice},
        },
        System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
    },
    core::{Interface, Result},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub struct Capture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: (u32, u32),
    /// The newest picture, where this program can read it, and its size.
    newest: Option<(ID3D11Texture2D, (u32, u32))>,
    /// Nothing has been copied into it yet.
    empty: bool,
}

fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let make = |kind: D3D_DRIVER_TYPE| {
        let (mut device, mut context) = (None, None);
        // SAFETY: both places outlive the call.
        unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)) }?;
        device.zip(context).ok_or_else(windows::core::Error::empty)
    };
    // A computer without a graphics card draws in software.
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))
}

fn sized((width, height): (u32, u32)) -> SizeInt32 {
    SizeInt32 { Width: width as i32, Height: height as i32 }
}

impl Capture {
    /// `arrived` is called on this same thread for each new picture.
    pub fn new(visual: &Visual, size: (u32, u32), arrived: impl Fn() + 'static) -> Result<Self> {
        let (device, context) = device()?;
        // SAFETY: the device is a real one, made above.
        let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?) }?.cast()?;
        let item = GraphicsCaptureItem::CreateFromVisual(visual)?;
        let pool = Direct3D11CaptureFramePool::Create(&winrt, FORMAT, 2, sized(size))?;
        let arrived = Alone(arrived);
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            arrived.call();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        session.StartCapture()?;
        Ok(Self { device, context, winrt, pool, session, size, newest: None, empty: true })
    }

    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if self.size == size {
            return Ok(());
        }
        self.size = size;
        self.forget();
        self.pool.Recreate(&self.winrt, FORMAT, 2, sized(size))
    }

    /// The last picture is of something else.
    pub fn forget(&mut self) {
        self.empty = true;
    }

    pub fn has_one(&self) -> bool {
        !self.empty
    }

    /// Fetches the newest picture. False if there is none of the right size.
    pub fn take(&mut self) -> Result<bool> {
        let mut last = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            last = Some(frame);
        }
        let Some(frame) = last else { return Ok(false) };
        if frame.ContentSize()? != sized(self.size) {
            return Ok(false);
        }
        // SAFETY: the picture is a Direct3D texture, as documented.
        let picture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface() }?;
        let mut about = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills in the structure we pass.
        unsafe { picture.GetDesc(&mut about) };
        let (width, height) = self.size;
        if about.Width < width || about.Height < height {
            return Ok(false);
        }
        if self.newest.as_ref().is_none_or(|(_, size)| *size != self.size) {
            let wanted = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut made = None;
            // SAFETY: the description and the place for the answer outlive the call.
            unsafe { self.device.CreateTexture2D(&wanted, None, Some(&mut made)) }?;
            self.newest = made.map(|made| (made, self.size));
        }
        let Some((newest, _)) = &self.newest else { return Ok(false) };
        let part = D3D11_BOX { left: 0, top: 0, front: 0, right: width, bottom: height, back: 1 };
        // SAFETY: both textures are on this device, and the part is inside both.
        unsafe { self.context.CopySubresourceRegion(newest, 0, 0, 0, 0, &picture, 0, Some(&part)) };
        self.empty = false;
        Ok(true)
    }

    /// Gives the newest picture to `read`: its colours, and how long each row is.
    pub fn read(&self, read: impl FnOnce(&[u8], usize)) -> Result<bool> {
        let Some((newest, size)) = self.newest.as_ref().filter(|(_, size)| !self.empty && *size == self.size) else { return Ok(false) };
        let mut place = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the texture was made to be read, and is let go of below. Its
        // rows are `RowPitch` long and there are as many as it is high.
        unsafe {
            self.context.Map(newest, 0, D3D11_MAP_READ, 0, Some(&mut place))?;
            let row = place.RowPitch as usize;
            read(std::slice::from_raw_parts(place.pData.cast::<u8>(), row * (size.1 as usize - 1) + size.0 as usize * 4), row);
            self.context.Unmap(newest, 0);
        }
        Ok(true)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Windows asks for something that could be used from any thread. A pool made
/// with `Create` only ever calls back on the thread that made it.
struct Alone<F>(F);
// SAFETY: see above.
unsafe impl<F> Send for Alone<F> {}

impl<F: Fn()> Alone<F> {
    fn call(&self) {
        (self.0)();
    }
}
