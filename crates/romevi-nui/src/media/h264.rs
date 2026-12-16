// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! H.264 video in pages, decoded by Windows.
//!
//! ROME VI ships no patented codec, and GStreamer's own Windows plugins have no H.264 video
//! decoder that is Windows' (its Media Foundation plugin decodes only AAC and MP3; its Direct3D
//! decoders carry their own H.264 decoding and need a graphics card that does it). This is a
//! small GStreamer element, `romevih264dec`, around Windows' own H.264 decoder: the Media
//! Foundation transform `CLSID_MSH264DecoderMFT` (`msmpeg2vdec.dll`). Windows pays for the
//! codec; it decodes on the graphics card when it can (DXVA, given a Direct3D 11 device) and
//! on the processor otherwise.
//!
//! [`register`] adds it to the host's GStreamer, in this process only (no plugin file, nothing
//! in the plugin registry on disk), before the engine looks at what it can play: then
//! `canPlayType('video/mp4; codecs="avc1…"')` answers truthfully. It is registered only if
//! Windows has the decoder: Windows N editions without the Media Feature Pack have no Media
//! Foundation at all (`mfplat.dll`, loaded here by name and never linked, so the program
//! still starts there), and a Wine without one fails the same check. Without it an MP4's
//! picture stays blank and its sound plays, as before.
//!
//! The decoder runs in the host's process, inside its sandbox (AppContainer, job): it needs
//! nothing the sandbox refuses (no file, no network, no other process; the graphics card is
//! open to an AppContainer).
//!
//! Input is H.264 in byte-stream form, a whole access unit per buffer (`h264parse` gives that
//! from MP4); output is NV12 in system memory, which the player converts as it does any video.
use gst::glib;
use gst::prelude::*;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11CreateDevice,
    ID3D11Device, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264DecoderMFT, IMF2DBuffer, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer,
    IMFMediaType, IMFSample, IMFTransform, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE,
    MF_SA_D3D11_AWARE, MF_VERSION, MFMediaType_Video, MFSTARTUP_LITE, MFT_MESSAGE_COMMAND_DRAIN,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoArea,
    MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{HRESULT, Interface, s, w};

/// The element's name in GStreamer.
pub const NAME: &str = "romevih264dec";

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT;
type CreateSample = unsafe extern "system" fn(*mut Option<IMFSample>) -> HRESULT;
type CreateMemoryBuffer = unsafe extern "system" fn(u32, *mut Option<IMFMediaBuffer>) -> HRESULT;
type CreateDeviceManager =
    unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT;
type Proc = unsafe extern "system" fn() -> isize;

/// The Media Foundation functions this needs, from `mfplat.dll` as Windows has it.
struct Platform {
    create_media_type: CreateMediaType,
    create_sample: CreateSample,
    create_memory_buffer: CreateMemoryBuffer,
    create_device_manager: CreateDeviceManager,
}

static PLATFORM: OnceLock<Option<Platform>> = OnceLock::new();

/// Media Foundation, started once for the process (and never stopped: the host ends with it).
fn platform() -> Option<&'static Platform> {
    PLATFORM
        .get_or_init(|| {
            // SAFETY: a system library by name, from System32 only; each function is looked up
            // by its documented name and given its documented signature.
            unsafe {
                let library =
                    LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                let find = |name| GetProcAddress(library, name);
                let found = (|| {
                    let startup = std::mem::transmute::<Proc, Startup>(find(s!("MFStartup"))?);
                    let platform = Platform {
                        create_media_type: std::mem::transmute::<Proc, CreateMediaType>(find(s!(
                            "MFCreateMediaType"
                        ))?),
                        create_sample: std::mem::transmute::<Proc, CreateSample>(find(s!(
                            "MFCreateSample"
                        ))?),
                        create_memory_buffer: std::mem::transmute::<Proc, CreateMemoryBuffer>(
                            find(s!("MFCreateMemoryBuffer"))?,
                        ),
                        create_device_manager: std::mem::transmute::<Proc, CreateDeviceManager>(
                            find(s!("MFCreateDXGIDeviceManager"))?,
                        ),
                    };
                    startup(MF_VERSION, MFSTARTUP_LITE).ok().ok()?;
                    Some(platform)
                })();
                if found.is_none() {
                    let _ = FreeLibrary(library);
                }
                found
            }
        })
        .as_ref()
}

fn media_type(platform: &Platform) -> windows::core::Result<IMFMediaType> {
    let mut made = None;
    // SAFETY: an out pointer to an empty interface slot.
    unsafe { (platform.create_media_type)(&mut made).ok()? };
    made.ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))
}

/// What the host says about H.264 in `framework.log`: whether Windows decodes it, and how.
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn note(text: String) {
    if let Ok(mut notes) = NOTES.lock() {
        notes.push(text);
    }
}

/// Notes since the last call, for the host to pass on.
pub fn notes() -> Vec<String> {
    NOTES
        .lock()
        .map(|mut notes| std::mem::take(&mut *notes))
        .unwrap_or_default()
}

/// Windows' H.264 decoder, if this Windows has one that takes H.264.
fn decoder(platform: &Platform) -> windows::core::Result<IMFTransform> {
    // SAFETY: a system COM class, created in this process (the MTA, see `register`).
    let transform: IMFTransform =
        unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)? };
    let input = media_type(platform)?;
    // SAFETY: plain attribute calls on objects this function owns.
    unsafe {
        input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        transform.SetInputType(0, &input, 0)?;
    }
    Ok(transform)
}

/// `ROMEVI_NUI_H264`, for testing and for a player whose graphics driver decodes badly:
/// `software` keeps the decoder off the graphics card, `off` plays no H.264 (as a Windows
/// without the decoder).
const SETTING: &str = "ROMEVI_NUI_H264";

static SOFTWARE: OnceLock<bool> = OnceLock::new();

fn software_only() -> bool {
    *SOFTWARE.get_or_init(|| {
        std::env::var(SETTING).is_ok_and(|value| value.eq_ignore_ascii_case("software"))
    })
}

/// Add `romevih264dec` to this process's GStreamer, if Windows has an H.264 decoder. Call once,
/// before the engine starts; initialises GStreamer. Says whether it was added.
pub fn register() -> bool {
    if gst::init().is_err() {
        return false;
    }
    if std::env::var(SETTING).is_ok_and(|value| value.eq_ignore_ascii_case("off")) {
        note(format!("H.264 video: not played ({SETTING}=off)"));
        return false;
    }
    // The process keeps a multithreaded COM apartment for as long as it runs: GStreamer's
    // threads, which do not set COM up, use the decoder from it.
    // SAFETY: no arguments; the cookie is never released.
    if unsafe { CoIncrementMTAUsage() }.is_err() {
        return false;
    }
    let Some(platform) = platform() else {
        note("H.264 video: not played (this Windows has no Media Foundation)".into());
        return false;
    };
    if let Err(error) = decoder(platform) {
        note(format!(
            "H.264 video: not played (this Windows has no H.264 decoder: {})",
            error.message()
        ));
        return false;
    }
    gst::Element::register(
        None,
        NAME,
        gst::Rank::PRIMARY,
        <imp::Decoder as glib::subclass::types::ObjectSubclass>::Type::static_type(),
    )
    .is_ok()
}

glib::wrapper! {
    pub struct H264Decoder(ObjectSubclass<imp::Decoder>)
        @extends gst_video::VideoDecoder, gst::Element, gst::Object;
}

mod imp {
    use super::*;
    use gst::subclass::prelude::*;
    use gst_video::prelude::*;
    use gst_video::subclass::prelude::*;
    use std::mem::ManuallyDrop;
    use std::sync::LazyLock;

    static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
        gst::DebugCategory::new(
            NAME,
            gst::DebugColorFlags::empty(),
            Some("Windows' H.264 decoder"),
        )
    });

    /// 100-nanosecond units, Media Foundation's, from GStreamer's nanoseconds and back.
    fn to_mf(time: gst::ClockTime) -> i64 {
        i64::try_from(time.nseconds() / 100).unwrap_or(i64::MAX)
    }
    fn from_mf(time: i64) -> gst::ClockTime {
        gst::ClockTime::from_nseconds(u64::try_from(time).unwrap_or(0).saturating_mul(100))
    }

    /// The picture the decoder gives, as the output type says.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Picture {
        /// What is shown: the display aperture.
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        /// The decoded frame (its height can be more than what is shown, 1088 for 1080).
        frame_height: u32,
        /// Bytes from a row to the next in a buffer that is not two-dimensional.
        stride: u32,
    }

    struct Session {
        transform: IMFTransform,
        /// The graphics card's device, while the decoder uses it.
        _manager: Option<IMFDXGIDeviceManager>,
        hardware: bool,
        /// The decoder gives its own output samples (it does, on the graphics card).
        provides: bool,
        /// Bytes an output sample needs, when this gives them.
        size: u32,
        picture: Picture,
        /// Whether GStreamer has been told the output's format for `picture`.
        negotiated: Option<Picture>,
        /// The stream's input format, which the output's (frame rate, aspect) follows.
        input: Option<gst_video::VideoCodecState<'static, gst_video::video_codec_state::Readable>>,
        noted: bool,
    }

    // SAFETY: Windows' H.264 decoder and Media Foundation's objects are free-threaded (both
    // threading models, used from the process's MTA), and a session is only ever used under
    // the element's lock.
    unsafe impl Send for Session {}

    #[derive(Default)]
    pub struct Decoder {
        session: Mutex<Option<Session>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Decoder {
        const NAME: &'static str = "RomeviH264Dec";
        type Type = super::H264Decoder;
        type ParentType = gst_video::VideoDecoder;
    }

    impl ObjectImpl for Decoder {}
    impl GstObjectImpl for Decoder {}

    impl ElementImpl for Decoder {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                gst::subclass::ElementMetadata::new(
                    "Windows H.264 decoder",
                    "Codec/Decoder/Video",
                    "H.264 decoded by Windows' own Media Foundation decoder",
                    "ROME VI",
                )
            });
            Some(&*METADATA)
        }

        fn pad_templates() -> &'static [gst::PadTemplate] {
            static TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
                // What Windows' decoder takes: 8-bit 4:2:0, up to 4096x2304.
                let sink = gst::Caps::builder("video/x-h264")
                    .field("stream-format", "byte-stream")
                    .field("alignment", "au")
                    .field(
                        "profile",
                        gst::List::new([
                            "constrained-baseline",
                            "baseline",
                            "main",
                            "high",
                            "constrained-high",
                            "progressive-high",
                        ]),
                    )
                    .field("width", gst::IntRange::new(1, 4096))
                    .field("height", gst::IntRange::new(1, 4096))
                    .build();
                let src = gst_video::VideoCapsBuilder::new()
                    .format(gst_video::VideoFormat::Nv12)
                    .build();
                vec![
                    gst::PadTemplate::new(
                        "sink",
                        gst::PadDirection::Sink,
                        gst::PadPresence::Always,
                        &sink,
                    )
                    .expect("the sink template"),
                    gst::PadTemplate::new(
                        "src",
                        gst::PadDirection::Src,
                        gst::PadPresence::Always,
                        &src,
                    )
                    .expect("the source template"),
                ]
            });
            TEMPLATES.as_ref()
        }
    }

    /// A Direct3D 11 device for the decoder, so that it decodes on the graphics card.
    fn device_manager(platform: &Platform) -> windows::core::Result<IMFDXGIDeviceManager> {
        let mut device: Option<ID3D11Device> = None;
        // SAFETY: out pointers to empty slots; the device is handed to the manager below.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
        let device = device.ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        // SAFETY: interface calls on the device made above.
        unsafe {
            let _ = device
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
        }
        let mut token = 0u32;
        let mut manager = None;
        // SAFETY: out pointers to a token and an empty slot.
        unsafe { (platform.create_device_manager)(&mut token, &mut manager).ok()? };
        let manager = manager.ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        // SAFETY: the device and the token the manager gave.
        unsafe { manager.ResetDevice(&device, token)? };
        Ok(manager)
    }

    /// Choose NV12 for the decoder's output, and say what its pictures are.
    fn choose_output(transform: &IMFTransform) -> windows::core::Result<Picture> {
        // SAFETY: interface calls on the decoder; the aperture is read into a struct of its
        // documented size.
        unsafe {
            let mut index = 0;
            let chosen = loop {
                let offered = transform.GetOutputAvailableType(0, index)?;
                if offered.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    transform.SetOutputType(0, &offered, 0)?;
                    break offered;
                }
                index += 1;
            };
            let size = chosen.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (frame_width, frame_height) = ((size >> 32) as u32, size as u32);
            let stride = chosen
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or(frame_width, |stride| (stride as i32).unsigned_abs());
            let mut picture = Picture {
                x: 0,
                y: 0,
                width: frame_width,
                height: frame_height,
                frame_height,
                stride,
            };
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut(
                (&raw mut area).cast::<u8>(),
                std::mem::size_of::<MFVideoArea>(),
            );
            if chosen
                .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
                .is_ok()
            {
                let x = u32::try_from(area.OffsetX.value).unwrap_or(0);
                let y = u32::try_from(area.OffsetY.value).unwrap_or(0);
                let width = u32::try_from(area.Area.cx).unwrap_or(0);
                let height = u32::try_from(area.Area.cy).unwrap_or(0);
                if width > 0 && height > 0 && x + width <= frame_width && y + height <= frame_height
                {
                    picture = Picture {
                        x,
                        y,
                        width,
                        height,
                        ..picture
                    };
                }
            }
            Ok(picture)
        }
    }

    /// Windows' decoder, set up for a stream of `width`x`height` at `rate` (when known), on the
    /// graphics card if `hardware` and it can.
    fn open(
        platform: &Platform,
        width: u32,
        height: u32,
        rate: Option<(u32, u32)>,
        hardware: bool,
    ) -> windows::core::Result<Session> {
        // SAFETY: interface calls on objects made here.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let mut manager = None;
            if hardware
                && transform
                    .GetAttributes()
                    .and_then(|attributes| attributes.GetUINT32(&MF_SA_D3D11_AWARE))
                    .is_ok_and(|aware| aware != 0)
            {
                let made = device_manager(platform)?;
                transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, made.as_raw() as usize)?;
                manager = Some(made);
            }
            let input = media_type(platform)?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            if width > 0 && height > 0 {
                input.SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    (u64::from(width) << 32) | u64::from(height),
                )?;
            }
            if let Some((numerator, denominator)) = rate {
                input.SetUINT64(
                    &MF_MT_FRAME_RATE,
                    (u64::from(numerator) << 32) | u64::from(denominator),
                )?;
            }
            transform.SetInputType(0, &input, 0)?;
            let picture = choose_output(&transform)?;
            let info = transform.GetOutputStreamInfo(0)?;
            let provides = info.dwFlags
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                    as u32
                != 0;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Session {
                transform,
                hardware: manager.is_some(),
                _manager: manager,
                provides,
                size: info.cbSize,
                picture,
                negotiated: None,
                input: None,
                noted: false,
            })
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: messages to the decoder this session owns.
            unsafe {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
            }
        }
    }

    impl Decoder {
        /// Hand GStreamer every picture the decoder has ready.
        fn pull(&self, session: &mut Session) -> Result<gst::FlowSuccess, gst::FlowError> {
            let platform = platform().ok_or(gst::FlowError::Error)?;
            loop {
                let sample = if session.provides {
                    None
                } else {
                    // SAFETY: Media Foundation's constructors, out pointers to empty slots.
                    unsafe {
                        let mut sample = None;
                        let mut buffer = None;
                        (platform.create_sample)(&mut sample)
                            .ok()
                            .and_then(|()| {
                                (platform.create_memory_buffer)(session.size, &mut buffer).ok()
                            })
                            .map_err(|_| gst::FlowError::Error)?;
                        let (Some(sample), Some(buffer)) = (sample, buffer) else {
                            return Err(gst::FlowError::Error);
                        };
                        sample
                            .AddBuffer(&buffer)
                            .map_err(|_| gst::FlowError::Error)?;
                        Some(sample)
                    }
                };
                let mut output = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(sample),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                // SAFETY: one output buffer for the decoder's one stream; what it holds after
                // the call (a sample, events) is taken back and released below.
                let result =
                    unsafe { session.transform.ProcessOutput(0, &mut output, &mut status) };
                // SAFETY: each slot taken once.
                let (sample, _events) = unsafe {
                    (
                        ManuallyDrop::take(&mut output[0].pSample),
                        ManuallyDrop::take(&mut output[0].pEvents),
                    )
                };
                match result {
                    Ok(()) => {
                        if let Some(sample) = sample {
                            self.picture(session, &sample)?;
                        }
                    }
                    Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                        return Ok(gst::FlowSuccess::Ok);
                    }
                    Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        session.picture = choose_output(&session.transform).map_err(|error| {
                            gst::error!(CAT, imp = self, "new output type: {error}");
                            gst::FlowError::NotNegotiated
                        })?;
                        // SAFETY: a query on the decoder.
                        if let Ok(info) = unsafe { session.transform.GetOutputStreamInfo(0) } {
                            session.size = info.cbSize;
                        }
                        gst::debug!(CAT, imp = self, "pictures now {:?}", session.picture);
                    }
                    Err(error) => {
                        gst::element_imp_error!(
                            self,
                            gst::StreamError::Decode,
                            ["Windows' H.264 decoder: {error}"]
                        );
                        return Err(gst::FlowError::Error);
                    }
                }
            }
        }

        /// Tell GStreamer the output's format, when it changed.
        fn negotiate_picture(&self, session: &mut Session) -> Result<(), gst::FlowError> {
            if session.negotiated == Some(session.picture) {
                return Ok(());
            }
            let decoder = self.obj();
            let state = decoder.set_output_state(
                gst_video::VideoFormat::Nv12,
                session.picture.width,
                session.picture.height,
                session.input.as_ref(),
            )?;
            decoder.negotiate(state)?;
            session.negotiated = Some(session.picture);
            Ok(())
        }

        /// Copy one decoded picture to the frame it belongs to, and send it on.
        fn picture(&self, session: &mut Session, sample: &IMFSample) -> Result<(), gst::FlowError> {
            self.negotiate_picture(session)?;
            let decoder = self.obj();
            // SAFETY: a query on the sample.
            let time = unsafe { sample.GetSampleTime() }.ok().map(from_mf);
            // The decoder gives pictures in display order with their input's time.
            let mut frame = match time.and_then(|time| {
                decoder
                    .frames()
                    .into_iter()
                    .find(|frame| frame.pts().map(to_mf) == Some(to_mf(time)))
            }) {
                Some(frame) => frame,
                None => match decoder.oldest_frame() {
                    Some(mut frame) => {
                        if time.is_some() {
                            frame.set_pts(time);
                        }
                        frame
                    }
                    None => return Ok(()),
                },
            };
            decoder.allocate_output_frame(&mut frame, None)?;
            let output_state = decoder
                .output_state()
                .ok_or(gst::FlowError::NotNegotiated)?;
            let info = output_state.info().clone();
            {
                let buffer = frame.output_buffer_mut().ok_or(gst::FlowError::Error)?;
                let mut target = gst_video::VideoFrameRef::from_buffer_ref_writable(buffer, &info)
                    .map_err(|_| gst::FlowError::Error)?;
                // SAFETY: the sample's first buffer, locked while it is copied, then unlocked.
                unsafe { copy(session, sample, &mut target) }.map_err(|error| {
                    gst::error!(CAT, imp = self, "reading a picture: {error}");
                    gst::FlowError::Error
                })?;
            }
            if !session.noted {
                session.noted = true;
                note(format!(
                    "H.264 video: Windows' decoder, {} ({}x{})",
                    if session.hardware {
                        "on the graphics card"
                    } else {
                        "on the processor"
                    },
                    session.picture.width,
                    session.picture.height
                ));
            }
            decoder.finish_frame(frame).map(|_| ())
        }
    }

    /// Copy the NV12 picture in `sample` into `target`.
    ///
    /// # Safety
    /// `sample` is a decoder's output sample in the session's output type.
    unsafe fn copy(
        session: &Session,
        sample: &IMFSample,
        target: &mut gst_video::VideoFrameRef<&mut gst::BufferRef>,
    ) -> windows::core::Result<()> {
        let picture = session.picture;
        // SAFETY: per the caller; every pointer read stays within the locked buffer.
        unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            // On the graphics card: a texture, read through a two-dimensional lock; its rows
            // for the colour start after the texture's height of brightness rows.
            let two_d = buffer.cast::<IMF2DBuffer>().ok();
            let rows = match buffer.cast::<IMFDXGIBuffer>() {
                Ok(dxgi) => {
                    let mut texture: *mut core::ffi::c_void = std::ptr::null_mut();
                    dxgi.GetResource(&ID3D11Texture2D::IID, &mut texture)?;
                    let texture = ID3D11Texture2D::from_raw(texture);
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    texture.GetDesc(&mut desc);
                    desc.Height
                }
                Err(_) => picture.frame_height,
            };
            let (base, pitch, length, unlock): (*const u8, usize, usize, Box<dyn Fn()>) =
                if let Some(two_d) = two_d.clone() {
                    let mut base = std::ptr::null_mut();
                    let mut pitch = 0i32;
                    two_d.Lock2D(&mut base, &mut pitch)?;
                    let pitch = pitch.unsigned_abs() as usize;
                    (
                        base,
                        pitch,
                        pitch * rows as usize * 3 / 2,
                        Box::new(move || {
                            let _ = two_d.Unlock2D();
                        }),
                    )
                } else {
                    let mut base = std::ptr::null_mut();
                    let mut current = 0u32;
                    buffer.Lock(&mut base, None, Some(&mut current))?;
                    let buffer = buffer.clone();
                    (
                        base,
                        picture.stride as usize,
                        current as usize,
                        Box::new(move || {
                            let _ = buffer.Unlock();
                        }),
                    )
                };
            let source = std::slice::from_raw_parts(base, length);
            let (x, y) = (picture.x as usize, picture.y as usize);
            let width = picture.width as usize;
            let height = picture.height as usize;
            let chroma = pitch * rows as usize;
            let mut result = Ok(());
            for (plane, (start, first, count)) in
                [(0usize, y, height), (chroma, y / 2, height.div_ceil(2))]
                    .into_iter()
                    .enumerate()
            {
                let stride = target.plane_stride()[plane] as usize;
                let Ok(data) = target.plane_data_mut(plane as u32) else {
                    result = Err(windows::core::Error::from_hresult(HRESULT(-1)));
                    break;
                };
                // Both planes are `width` bytes a row (NV12's colour is two bytes per two
                // pixels), from `x` (even, as an aperture over 4:2:0 must be).
                let row_bytes = width.min(stride);
                for row in 0..count {
                    let from = start + (first + row) * pitch + x;
                    let to = row * stride;
                    let (Some(from_row), Some(to_row)) = (
                        source.get(from..from + row_bytes),
                        data.get_mut(to..to + row_bytes),
                    ) else {
                        break;
                    };
                    to_row.copy_from_slice(from_row);
                }
            }
            unlock();
            result
        }
    }

    impl VideoDecoderImpl for Decoder {
        fn start(&self) -> Result<(), gst::ErrorMessage> {
            // Each buffer is a whole access unit (h264parse's alignment=au).
            self.obj().set_packetized(true);
            Ok(())
        }

        fn stop(&self) -> Result<(), gst::ErrorMessage> {
            *self.session.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Ok(())
        }

        fn set_format(
            &self,
            state: &gst_video::VideoCodecState<'static, gst_video::video_codec_state::Readable>,
        ) -> Result<(), gst::LoggableError> {
            let platform =
                platform().ok_or_else(|| gst::loggable_error!(CAT, "no Media Foundation"))?;
            let info = state.info();
            let rate = info.fps();
            let rate = (rate.numer() > 0 && rate.denom() > 0)
                .then(|| (rate.numer() as u32, rate.denom() as u32));
            let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(mut old) = session.take() {
                // What the old stream still holds goes out first.
                // SAFETY: a message to the old decoder.
                if unsafe { old.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0) }.is_ok() {
                    let _ = self.pull(&mut old);
                }
            }
            let opened = open(
                platform,
                info.width(),
                info.height(),
                rate,
                !software_only(),
            )
            .inspect_err(|error| {
                gst::warning!(CAT, imp = self, "on the graphics card: {error}");
            })
            .or_else(|_| open(platform, info.width(), info.height(), rate, false))
            .map_err(|error| gst::loggable_error!(CAT, "Windows' H.264 decoder: {error}"))?;
            gst::info!(
                CAT,
                imp = self,
                "opened, {} ({:?})",
                if opened.hardware {
                    "hardware"
                } else {
                    "software"
                },
                opened.picture
            );
            let mut opened = opened;
            opened.input = Some(state.clone());
            *session = Some(opened);
            Ok(())
        }

        fn handle_frame(
            &self,
            frame: gst_video::VideoCodecFrame,
        ) -> Result<gst::FlowSuccess, gst::FlowError> {
            let platform = platform().ok_or(gst::FlowError::Error)?;
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let session = guard.as_mut().ok_or(gst::FlowError::NotNegotiated)?;
            let input = {
                let buffer = frame.input_buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let length = u32::try_from(map.len()).map_err(|_| gst::FlowError::Error)?;
                // SAFETY: Media Foundation's constructors and a buffer locked for `length`
                // bytes while they are written.
                unsafe {
                    let mut sample = None;
                    let mut memory = None;
                    (platform.create_sample)(&mut sample)
                        .ok()
                        .and_then(|()| (platform.create_memory_buffer)(length, &mut memory).ok())
                        .map_err(|_| gst::FlowError::Error)?;
                    let (Some(sample), Some(memory)) = (sample, memory) else {
                        return Err(gst::FlowError::Error);
                    };
                    let mut data = std::ptr::null_mut();
                    memory
                        .Lock(&mut data, None, None)
                        .map_err(|_| gst::FlowError::Error)?;
                    std::ptr::copy_nonoverlapping(map.as_ptr(), data, map.len());
                    let _ = memory.Unlock();
                    memory
                        .SetCurrentLength(length)
                        .map_err(|_| gst::FlowError::Error)?;
                    sample
                        .AddBuffer(&memory)
                        .map_err(|_| gst::FlowError::Error)?;
                    if let Some(pts) = frame.pts() {
                        let _ = sample.SetSampleTime(to_mf(pts));
                    }
                    if let Some(duration) = frame.duration() {
                        let _ = sample.SetSampleDuration(to_mf(duration));
                    }
                    sample
                }
            };
            // The frame stays with the base class until its picture comes out.
            drop(frame);
            loop {
                // SAFETY: the decoder's one input stream and a sample it may keep.
                match unsafe { session.transform.ProcessInput(0, &input, 0) } {
                    Ok(()) => break,
                    Err(error) if error.code() == MF_E_NOTACCEPTING => {
                        // Full: take what it has, then give the access unit again.
                        self.pull(session)?;
                    }
                    Err(error) => {
                        gst::element_imp_error!(
                            self,
                            gst::StreamError::Decode,
                            ["Windows' H.264 decoder refused data: {error}"]
                        );
                        return Err(gst::FlowError::Error);
                    }
                }
            }
            self.pull(session)
        }

        fn drain(&self) -> Result<gst::FlowSuccess, gst::FlowError> {
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_mut() else {
                return Ok(gst::FlowSuccess::Ok);
            };
            // SAFETY: a message to the decoder.
            unsafe {
                session
                    .transform
                    .ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)
            }
            .map_err(|_| gst::FlowError::Error)?;
            self.pull(session)
        }

        fn finish(&self) -> Result<gst::FlowSuccess, gst::FlowError> {
            self.drain()
        }

        fn flush(&self) -> bool {
            let guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(session) = guard.as_ref() {
                // SAFETY: a message to the decoder.
                unsafe {
                    let _ = session
                        .transform
                        .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
                }
            }
            true
        }
    }
}
