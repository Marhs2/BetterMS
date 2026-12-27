//! 영상과 소리 하나. 디코딩과 소리 내기, 둘의 박자 맞추기는 Windows의 Media Foundation이 하고 여기서는 장면만 받아 온다.

/// 재생기. 화면을 그리는 스레드에서만 쓴다.
#[cfg(windows)]
pub use win::Clip;

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, OnceLock};
    use windows::core::{implement, s, w, Error, Interface, Result, BSTR, HRESULT, PCSTR};
    use windows::Win32::{
        Foundation::{E_FAIL, RECT, S_OK},
        Graphics::{Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, GUID_WICPixelFormat32bppBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnDemand}},
        Media::MediaFoundation::*,
        System::{Com::{CoCreateInstance, CLSCTX_INPROC_SERVER}, LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32}},
        UI::Shell::SHCreateMemStream,
    };

    type Make = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
    type Wrap = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;

    /// Media Foundation이 없는 Windows(N, 일부 Server)에서도 앱은 떠야 하므로 처음 재생할 때 찾는다.
    fn kit() -> Option<(Make, Wrap)> {
        static KIT: OnceLock<Option<(Make, Wrap)>> = OnceLock::new();
        *KIT.get_or_init(|| unsafe {
            let dll = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let get = |n: PCSTR| GetProcAddress(dll, n);
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(get(s!("MFStartup"))?);
            let kit = (std::mem::transmute::<_, Make>(get(s!("MFCreateAttributes"))?), std::mem::transmute::<_, Wrap>(get(s!("MFCreateMFByteStreamOnStream"))?));
            start(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok().then_some(kit)
        })
    }

    #[implement(IMFMediaEngineNotify)]
    struct Ear(Arc<AtomicBool>);
    impl IMFMediaEngineNotify_Impl for Ear_Impl {
        fn EventNotify(&self, event: u32, kind: usize, why: u32) -> Result<()> {
            eprintln!("{} 신호 {event} {kind} {why:#x}", super::now());
            if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 { eprintln!("재생하지 못했습니다: {kind} {why:#x}"); self.0.store(true, Relaxed) }
            Ok(())
        }
    }

    pub struct Clip { it: IMFMediaEngine, bad: Arc<AtomicBool>, /** 장면을 받는 그림과 그 크기 */ paper: Option<(IWICBitmap, [u32; 2])> }

    impl Clip {
        /// `name`의 확장자로 무엇인지 알려 준다.
        pub fn open(bytes: &[u8], name: &str, sound: bool) -> Result<Clip> {
            eprintln!("{} 열기 {name}", super::now());
            let (make, wrap) = kit().ok_or(Error::from(E_FAIL))?;
            eprintln!("{} 불러옴", super::now());
            let bad = Arc::new(AtomicBool::new(false));
            unsafe {
                let mut raw = std::ptr::null_mut();
                make(&mut raw, 2).ok()?;
                let set = IMFAttributes::from_raw(raw);
                let ear: IMFMediaEngineNotify = Ear(bad.clone()).into();
                set.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &ear)?;
                if !sound { set.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)? }
                let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
                let clip = Clip { it: f.CreateInstance(if sound { MF_MEDIA_ENGINE_AUDIOONLY.0 as u32 } else { 0 }, &set)?, bad, paper: None };
                let held = SHCreateMemStream(Some(bytes)).ok_or(Error::from(E_FAIL))?;
                let mut raw = std::ptr::null_mut();
                wrap(held.as_raw(), &mut raw).ok()?;
                clip.it.cast::<IMFMediaEngineEx>()?.SetSourceFromByteStream(&IMFByteStream::from_raw(raw), &BSTR::from(name))?;
                eprintln!("{} 넘김", super::now());
                Ok(clip)
            }
        }
        pub fn play(&self) { unsafe { if self.ended() { let _ = self.it.SetCurrentTime(0.0); } let _ = self.it.Play(); } }
        pub fn pause(&self) { unsafe { let _ = self.it.Pause(); } }
        pub fn seek(&self, at: f64) { unsafe { let _ = self.it.SetCurrentTime(at); } }
        pub fn mute(&self, on: bool) { unsafe { let _ = self.it.SetMuted(on); } }
        /// 끝까지 간 것도 멈춘 것이다.
        pub fn still(&self) -> bool { unsafe { self.it.IsPaused().as_bool() || self.ended() } }
        fn ended(&self) -> bool { unsafe { self.it.IsEnded().as_bool() } }
        pub fn failed(&self) -> bool { self.bad.load(Relaxed) }
        /// 지금과 끝(초). 끝은 아직 모르면 0.
        pub fn time(&self) -> [f64; 2] { unsafe { [self.it.GetCurrentTime(), self.it.GetDuration()].map(|n| if n.is_finite() { n.max(0.0) } else { 0.0 }) } }

        /// 새 장면이 있으면 가져온다. `room`(화면의 점)보다 크게는 받지 않는다.
        /// shortcut: 그래픽 카드를 쓰지 않고 풀어서 화면 스레드로 옮긴다. 4K 영상이 끊기면 DXGI 관리자를 붙이고 텍스처를 그대로 그려야 한다.
        pub fn frame(&mut self, room: [f32; 2]) -> Option<image::RgbaImage> {
            unsafe {
                let mut at = 0;
                if (Interface::vtable(&self.it).OnVideoStreamTick)(self.it.as_raw(), &mut at) != S_OK { return None }
                eprintln!("{} 장면 {at} {:?}", super::now(), self.time());
                let (mut w, mut h) = (0, 0);
                self.it.GetNativeVideoSize(Some(&mut w), Some(&mut h)).ok()?;
                if w == 0 || h == 0 { return None }
                // 점이 네모나지 않은 영상은 보이는 비율로 받는다.
                let (mut x, mut y) = (0, 0);
                let _ = self.it.GetVideoAspectRatio(Some(&mut x), Some(&mut y));
                let n = super::shrink([w, h], if x > 0 && y > 0 { [x, y] } else { [w, h] }, room);
                if self.paper.as_ref().is_none_or(|p| p.1 != n) { self.paper = Some((sheet(n)?, n)) }
                let p = &self.paper.as_ref()?.0;
                self.it.TransferVideoFrame(p, None, &RECT { left: 0, top: 0, right: n[0] as i32, bottom: n[1] as i32 }, None).ok()?;
                let mut b = vec![0; (n[0] * n[1] * 4) as usize];
                p.CopyPixels(std::ptr::null(), n[0] * 4, &mut b).ok()?;
                for c in b.chunks_exact_mut(4) { c[3] = 255 }
                image::RgbaImage::from_raw(n[0], n[1], b)
            }
        }
    }
    impl Drop for Clip { fn drop(&mut self) { unsafe { let _ = self.it.Shutdown(); } } }

    fn sheet([w, h]: [u32; 2]) -> Option<IWICBitmap> {
        unsafe {
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            f.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnDemand).or_else(|_| f.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGR, WICBitmapCacheOnDemand)).ok()
        }
    }
}

fn now() -> String { static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); format!("{:.2}", T.get_or_init(std::time::Instant::now).elapsed().as_secs_f32()) }
/// 받을 장면의 크기. 영상보다도, 보일 자리보다도 크지 않다.
#[cfg_attr(not(windows), allow(dead_code))]
fn shrink([w, h]: [u32; 2], [x, y]: [u32; 2], room: [f32; 2]) -> [u32; 2] {
    let (x, y) = (x as f32, y as f32);
    // 점의 수가 줄지 않는 쪽으로 맞춘다.
    let k = (w as f32 / x).max(h as f32 / y).min(room[0] / x).min(room[1] / y);
    [x, y].map(|n| (n * k).round().clamp(2.0, 3840.0) as u32)
}

/// Windows 밖에서는 틀지 못한다. 시험할 때만 트는 척한다.
#[cfg(not(windows))]
pub struct Clip(std::cell::Cell<bool>);
#[cfg(not(windows))]
impl Clip {
    pub fn open(_: &[u8], _: &str, _: bool) -> Result<Clip, ()> { if cfg!(test) { Ok(Clip(Default::default())) } else { Err(()) } }
    pub fn play(&self) { self.0.set(true) }
    pub fn pause(&self) { self.0.set(false) }
    pub fn seek(&self, _: f64) {}
    pub fn mute(&self, _: bool) {}
    pub fn still(&self) -> bool { !self.0.get() }
    pub fn failed(&self) -> bool { false }
    pub fn time(&self) -> [f64; 2] { [0.0; 2] }
    pub fn frame(&mut self, _: [f32; 2]) -> Option<image::RgbaImage> { None }
}

#[cfg(test)]
#[test]
fn frames_fit_the_place() {
    assert_eq!(shrink([1920, 1080], [16, 9], [960.0, 800.0]), [960, 540]);
    assert_eq!(shrink([160, 90], [16, 9], [960.0, 800.0]), [160, 90]);
    // DVD처럼 점이 길쭉한 영상
    assert_eq!(shrink([720, 480], [16, 9], [4000.0, 4000.0]), [853, 480]);
}
