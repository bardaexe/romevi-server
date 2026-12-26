// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevijpegdec`: a GStreamer video decoder of JPEG pictures, one picture a buffer (as an MP4's
//! demuxer gives a Motion JPEG track's samples), out as raw RGBx video. Registered in this
//! process only ([`register`]), at primary rank, before the engine asks what it can play. It runs
//! in the host's process and sandbox and needs nothing from the system.

use super::picture::{self, BYTES_PER_PIXEL, MOST_SIDE};
use gst::glib;
use gst::prelude::*;
use std::sync::Mutex;

/// The element's name in GStreamer.
pub const NAME: &str = "romevijpegdec";

/// What the host says about Motion JPEG in `framework.log`.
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

/// Add `romevijpegdec` to this process's GStreamer. Call once, before the engine starts;
/// initialises GStreamer. Says whether it was added.
pub fn register() -> bool {
    if gst::init().is_err() {
        return false;
    }
    let added = gst::Element::register(
        None,
        NAME,
        gst::Rank::PRIMARY,
        <imp::Decoder as glib::subclass::types::ObjectSubclass>::Type::static_type(),
    )
    .is_ok();
    if added {
        note("Motion JPEG video: played by ROME VI's own decoder".into());
    }
    added
}

glib::wrapper! {
    pub struct JpegDecoder(ObjectSubclass<imp::Decoder>)
        @extends gst_video::VideoDecoder, gst::Element, gst::Object;
}

mod imp {
    use super::*;
    use gst::subclass::prelude::*;
    use gst_video::prelude::*;
    use gst_video::subclass::prelude::*;
    use std::sync::LazyLock;

    static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
        gst::DebugCategory::new(
            NAME,
            gst::DebugColorFlags::empty(),
            Some("ROME VI's JPEG decoder"),
        )
    });

    type InputState = gst_video::VideoCodecState<'static, gst_video::video_codec_state::Readable>;

    /// What the element knows of its stream.
    #[derive(Default)]
    struct Stream {
        /// The stream's input format, which the output's (frame rate, aspect) follows.
        input: Option<InputState>,
        /// The size GStreamer has been told the output is.
        negotiated: Option<(u32, u32)>,
    }

    #[derive(Default)]
    pub struct Decoder {
        stream: Mutex<Stream>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Decoder {
        const NAME: &'static str = "RomeviJpegDec";
        type Type = super::JpegDecoder;
        type ParentType = gst_video::VideoDecoder;
    }

    impl ObjectImpl for Decoder {}
    impl GstObjectImpl for Decoder {}

    impl ElementImpl for Decoder {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                gst::subclass::ElementMetadata::new(
                    "ROME VI JPEG decoder",
                    "Codec/Decoder/Image",
                    "JPEG pictures, as Motion JPEG video, decoded by ROME VI",
                    "ROME VI",
                )
            });
            Some(&*METADATA)
        }

        fn pad_templates() -> &'static [gst::PadTemplate] {
            static TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
                let side = i32::try_from(MOST_SIDE).unwrap_or(i32::MAX);
                let sink = gst::Caps::builder("image/jpeg")
                    .field("width", gst::IntRange::new(1, side))
                    .field("height", gst::IntRange::new(1, side))
                    .build();
                let src = gst_video::VideoCapsBuilder::new()
                    .format(gst_video::VideoFormat::Rgbx)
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

    impl Decoder {
        /// The size the stream's format says its pictures are, when it says one.
        fn stream_size(stream: &Stream) -> Option<(u32, u32)> {
            let info = stream.input.as_ref()?.info();
            (info.width() > 0 && info.height() > 0).then(|| (info.width(), info.height()))
        }

        /// Tell GStreamer the output is `width` by `height`, when it was not told so.
        fn negotiate_size(
            &self,
            stream: &mut Stream,
            size: (u32, u32),
        ) -> Result<(), gst::FlowError> {
            if stream.negotiated == Some(size) {
                return Ok(());
            }
            let decoder = self.obj();
            let state = decoder.set_output_state(
                gst_video::VideoFormat::Rgbx,
                size.0,
                size.1,
                stream.input.as_ref(),
            )?;
            decoder.negotiate(state)?;
            stream.negotiated = Some(size);
            Ok(())
        }
    }

    /// Copy `picture`'s rows into `target`, row by row (its rows may be padded).
    fn copy(
        picture: &picture::Picture,
        target: &mut gst_video::VideoFrameRef<&mut gst::BufferRef>,
    ) -> Result<(), gst::FlowError> {
        let row_bytes = picture.width as usize * BYTES_PER_PIXEL;
        let stride =
            usize::try_from(target.plane_stride()[0]).map_err(|_| gst::FlowError::Error)?;
        let plane = target
            .plane_data_mut(0)
            .map_err(|_| gst::FlowError::Error)?;
        for (row, source) in picture.rows.chunks_exact(row_bytes).enumerate() {
            let at = row * stride;
            let line = plane
                .get_mut(at..at + row_bytes)
                .ok_or(gst::FlowError::Error)?;
            line.copy_from_slice(source);
        }
        Ok(())
    }

    impl VideoDecoderImpl for Decoder {
        fn start(&self) -> Result<(), gst::ErrorMessage> {
            // Each buffer is a whole picture (a sample of the MP4's track).
            self.obj().set_packetized(true);
            Ok(())
        }

        fn stop(&self) -> Result<(), gst::ErrorMessage> {
            *self.stream.lock().unwrap_or_else(|e| e.into_inner()) = Stream::default();
            Ok(())
        }

        fn set_format(&self, state: &InputState) -> Result<(), gst::LoggableError> {
            let mut stream = self.stream.lock().unwrap_or_else(|e| e.into_inner());
            stream.input = Some(state.clone());
            stream.negotiated = None;
            Ok(())
        }

        fn handle_frame(
            &self,
            mut frame: gst_video::VideoCodecFrame,
        ) -> Result<gst::FlowSuccess, gst::FlowError> {
            let mut stream = self.stream.lock().unwrap_or_else(|e| e.into_inner());
            let decoded = {
                let buffer = frame.input_buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                picture::decode(&map, Self::stream_size(&stream))
            };
            let decoder = self.obj();
            let picture = match decoded {
                Ok(picture) => picture,
                Err(why) => {
                    // One broken picture is left out; the video goes on.
                    gst::warning!(CAT, imp = self, "{why}");
                    decoder.release_frame(frame);
                    return Ok(gst::FlowSuccess::Ok);
                }
            };
            self.negotiate_size(&mut stream, (picture.width, picture.height))?;
            drop(stream);
            decoder.allocate_output_frame(&mut frame, None)?;
            let info = decoder
                .output_state()
                .ok_or(gst::FlowError::NotNegotiated)?
                .info()
                .clone();
            {
                let buffer = frame.output_buffer_mut().ok_or(gst::FlowError::Error)?;
                let mut target = gst_video::VideoFrameRef::from_buffer_ref_writable(buffer, &info)
                    .map_err(|_| gst::FlowError::Error)?;
                copy(&picture, &mut target)?;
            }
            decoder.finish_frame(frame)
        }
    }
}
