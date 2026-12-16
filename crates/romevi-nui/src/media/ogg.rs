// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Ogg sound (Opus, Vorbis) in pages, at the right speed.
//!
//! The engine hands GStreamer a page's media as a stream of bytes it can seek in (Servo's
//! `servosrc`), so GStreamer's Ogg demuxer works in push mode. There, before playing, it reads
//! the end of the file to learn its duration, then seeks back to the start. When the last
//! buffer it reads holds the end of more than one Ogg page, the page after the one that ends
//! that check is put into the stream's packet assembler and never taken out: the seek back
//! does not reset it (`gst_ogg_demux_reset_streams` leaves `ogg_stream_state` as it is;
//! GStreamer 1.26.11 and 1.28.10 alike). The first packet out after the seek is then that
//! stale one from the end of the file: the stream starts at its last timestamp, the first
//! second of sound is played against a clock that is seconds ahead, and the rest falls before
//! the segment and is dropped. A short sound is "played far too fast", or cut short. Whether a
//! file is hit depends only on where its pages end, which is why some files (often mono Opus,
//! whose pages are small) were and others were not.
//!
//! The fix is here rather than in GStreamer's binaries, which ROME VI ships unmodified:
//! `romevioggdemux` is GStreamer's own `oggdemux` behind `romevioggpages`, which hands it the
//! bytes one whole Ogg page at a time. The page that ends the duration check is then the last
//! thing in its buffer, and the demuxer drops what follows until its seek is done, as it means
//! to. It is registered in this process above `oggdemux`, so the player takes it for every Ogg
//! file; seeking and the duration work as before.
#[cfg(feature = "media")]
pub use element::{Demux, Pages, register};

/// An Ogg page's fixed header, in bytes (RFC 3533): the segment table follows it.
const PAGE_HEADER: usize = 27;
/// Where in an Ogg page's header its number of segments is (RFC 3533).
const SEGMENT_COUNT_AT: usize = 26;

/// How many bytes at the start of `data` to pass on as one buffer: a whole Ogg page, or what
/// comes before the next page (bytes that are not Ogg, for the demuxer to skip as it does);
/// `None` until a whole page is there.
pub fn next_chunk(data: &[u8]) -> Option<usize> {
    const CAPTURE: &[u8] = b"OggS";
    if data.len() < CAPTURE.len() {
        return None;
    }
    if !data.starts_with(CAPTURE) {
        return match data[1..]
            .windows(CAPTURE.len())
            .position(|window| window == CAPTURE)
        {
            Some(at) => Some(at + 1),
            // Keep the last bytes: they may be the start of a capture pattern.
            None => Some(data.len() - (CAPTURE.len() - 1)),
        };
    }
    // The page header: 27 bytes, then a segment table of `segments` lengths.
    let segments = usize::from(*data.get(SEGMENT_COUNT_AT)?);
    let table = data.get(PAGE_HEADER..PAGE_HEADER + segments)?;
    let size = PAGE_HEADER
        + segments
        + table
            .iter()
            .map(|&length| usize::from(length))
            .sum::<usize>();
    (data.len() >= size).then_some(size)
}

#[cfg(feature = "media")]
mod element {
    use super::next_chunk;
    use gst::glib;
    use gst::prelude::*;
    use gst::subclass::prelude::*;

    /// Add `romevioggdemux` (and the `romevioggpages` it uses) to this process's GStreamer, if it
    /// has `oggdemux`. Call after GStreamer is initialised, before the engine starts.
    pub fn register() -> bool {
        if gst::init().is_err() {
            return false;
        }
        if gst::ElementFactory::find("oggdemux").is_none() {
            return false;
        }
        gst::Element::register(
            None,
            "romevioggpages",
            gst::Rank::NONE,
            Pages::static_type(),
        )
        .and_then(|()| {
            gst::Element::register(
                None,
                "romevioggdemux",
                gst::Rank::PRIMARY + 1,
                Demux::static_type(),
            )
        })
        .is_ok()
    }

    glib::wrapper! {
        /// Bytes in, the same bytes out one whole Ogg page per buffer.
        pub struct Pages(ObjectSubclass<pages::Pages>) @extends gst::Element, gst::Object;
    }

    glib::wrapper! {
        /// `oggdemux`, fed one whole page at a time.
        pub struct Demux(ObjectSubclass<demux::Demux>) @extends gst::Bin, gst::Element, gst::Object;
    }

    fn ogg_caps() -> gst::Caps {
        // What oggdemux takes.
        "application/ogg; audio/ogg; video/ogg; application/kate"
            .parse()
            .unwrap_or_else(|_| gst::Caps::new_any())
    }

    mod pages {
        use super::*;
        use std::sync::{LazyLock, Mutex};

        pub struct Pages {
            sink: gst::Pad,
            src: gst::Pad,
            /// Bytes received and not yet a whole page.
            pending: Mutex<Vec<u8>>,
        }

        impl Pages {
            fn chain(&self, buffer: gst::Buffer) -> Result<gst::FlowSuccess, gst::FlowError> {
                let chunks = {
                    let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                    let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
                    pending.extend_from_slice(&map);
                    let mut chunks = Vec::new();
                    while let Some(size) = next_chunk(&pending) {
                        chunks.push(gst::Buffer::from_mut_slice(
                            pending.drain(..size).collect::<Vec<u8>>(),
                        ));
                    }
                    chunks
                };
                for chunk in chunks {
                    self.src.push(chunk)?;
                }
                Ok(gst::FlowSuccess::Ok)
            }

            fn sink_event(&self, pad: &gst::Pad, event: gst::Event) -> bool {
                match event.view() {
                    gst::EventView::FlushStop(_) => {
                        self.pending
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clear();
                    }
                    gst::EventView::Eos(_) => {
                        // What is left (a cut-off page) goes too: the demuxer decides about it.
                        let rest = std::mem::take(
                            &mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()),
                        );
                        if !rest.is_empty() {
                            let _ = self.src.push(gst::Buffer::from_mut_slice(rest));
                        }
                    }
                    _ => {}
                }
                gst::Pad::event_default(pad, Some(&*self.obj()), event)
            }
        }

        #[glib::object_subclass]
        impl ObjectSubclass for Pages {
            const NAME: &'static str = "RomeviOggPages";
            type Type = super::Pages;
            type ParentType = gst::Element;

            fn with_class(klass: &Self::Class) -> Self {
                let sink = gst::Pad::builder_from_template(
                    &klass.pad_template("sink").expect("the sink template"),
                )
                .chain_function(|_, parent, buffer| {
                    Pages::catch_panic_pad_function(
                        parent,
                        || Err(gst::FlowError::Error),
                        |pages| pages.chain(buffer),
                    )
                })
                .event_function(|pad, parent, event| {
                    Pages::catch_panic_pad_function(
                        parent,
                        || false,
                        |pages| pages.sink_event(pad, event),
                    )
                })
                .flags(gst::PadFlags::PROXY_CAPS | gst::PadFlags::PROXY_ALLOCATION)
                .build();
                let src = gst::Pad::builder_from_template(
                    &klass.pad_template("src").expect("the source template"),
                )
                .flags(gst::PadFlags::PROXY_CAPS | gst::PadFlags::PROXY_ALLOCATION)
                .build();
                Self {
                    sink,
                    src,
                    pending: Mutex::new(Vec::new()),
                }
            }
        }

        impl ObjectImpl for Pages {
            fn constructed(&self) {
                self.parent_constructed();
                let element = self.obj();
                let _ = element.add_pad(&self.sink);
                let _ = element.add_pad(&self.src);
            }
        }

        impl GstObjectImpl for Pages {}

        impl ElementImpl for Pages {
            fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
                static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                    gst::subclass::ElementMetadata::new(
                        "Ogg pages",
                        "Generic",
                        "Passes an Ogg stream on one whole page per buffer",
                        "ROME VI",
                    )
                });
                Some(&*METADATA)
            }

            fn pad_templates() -> &'static [gst::PadTemplate] {
                static TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
                    let caps = ogg_caps();
                    [gst::PadDirection::Sink, gst::PadDirection::Src]
                        .into_iter()
                        .filter_map(|direction| {
                            let name = if direction == gst::PadDirection::Sink {
                                "sink"
                            } else {
                                "src"
                            };
                            gst::PadTemplate::new(name, direction, gst::PadPresence::Always, &caps)
                                .ok()
                        })
                        .collect()
                });
                TEMPLATES.as_ref()
            }

            fn change_state(
                &self,
                transition: gst::StateChange,
            ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
                if transition == gst::StateChange::PausedToReady {
                    self.pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear();
                }
                self.parent_change_state(transition)
            }
        }
    }

    mod demux {
        use super::*;
        use std::sync::LazyLock;

        #[derive(Default)]
        pub struct Demux;

        #[glib::object_subclass]
        impl ObjectSubclass for Demux {
            const NAME: &'static str = "RomeviOggDemux";
            type Type = super::Demux;
            type ParentType = gst::Bin;
        }

        impl ObjectImpl for Demux {
            fn constructed(&self) {
                self.parent_constructed();
                let bin = self.obj();
                let pages = glib::Object::new::<super::Pages>();
                let Ok(demux) = gst::ElementFactory::make("oggdemux").build() else {
                    return;
                };
                if bin.add_many([pages.upcast_ref(), &demux]).is_err()
                    || pages.link(&demux).is_err()
                {
                    return;
                }
                if let (Some(template), Some(target)) =
                    (bin.pad_template("sink"), pages.static_pad("sink"))
                    && let Ok(ghost) = gst::GhostPad::from_template_with_target(&template, &target)
                {
                    let _ = bin.add_pad(&ghost);
                }
                // The demuxer's streams are the bin's.
                let weak = bin.downgrade();
                demux.connect_pad_added(move |_, pad| {
                    let Some(bin) = weak.upgrade() else {
                        return;
                    };
                    let Some(template) = bin.pad_template("src_%s") else {
                        return;
                    };
                    let Ok(builder) =
                        gst::GhostPad::builder_from_template_with_target(&template, pad)
                    else {
                        return;
                    };
                    let ghost = builder.name(pad.name().as_str()).build();
                    let _ = ghost.set_active(true);
                    let _ = bin.add_pad(&ghost);
                });
                let weak = bin.downgrade();
                demux.connect_pad_removed(move |_, pad| {
                    if let Some(bin) = weak.upgrade()
                        && let Some(ghost) = bin.static_pad(pad.name().as_str())
                    {
                        let _ = ghost.set_active(false);
                        let _ = bin.remove_pad(&ghost);
                    }
                });
                let weak = bin.downgrade();
                demux.connect_no_more_pads(move |_| {
                    if let Some(bin) = weak.upgrade() {
                        bin.no_more_pads();
                    }
                });
            }
        }

        impl GstObjectImpl for Demux {}

        impl ElementImpl for Demux {
            fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
                static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                    gst::subclass::ElementMetadata::new(
                        "Ogg demuxer, page by page",
                        "Codec/Demuxer",
                        "GStreamer's Ogg demuxer, given one whole page at a time",
                        "ROME VI",
                    )
                });
                Some(&*METADATA)
            }

            fn pad_templates() -> &'static [gst::PadTemplate] {
                static TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
                    [
                        gst::PadTemplate::new(
                            "sink",
                            gst::PadDirection::Sink,
                            gst::PadPresence::Always,
                            &ogg_caps(),
                        ),
                        gst::PadTemplate::new(
                            "src_%s",
                            gst::PadDirection::Src,
                            gst::PadPresence::Sometimes,
                            &gst::Caps::new_any(),
                        ),
                    ]
                    .into_iter()
                    .filter_map(Result::ok)
                    .collect()
                });
                TEMPLATES.as_ref()
            }
        }

        impl BinImpl for Demux {}
    }
}

#[cfg(test)]
mod tests {
    use super::next_chunk;

    fn page(body: usize) -> Vec<u8> {
        let mut page = b"OggS".to_vec();
        page.extend_from_slice(&[0; 22]);
        let mut table = Vec::new();
        let mut left = body;
        loop {
            let length = left.min(255);
            table.push(length as u8);
            left -= length;
            if length < 255 {
                break;
            }
        }
        page.push(table.len() as u8);
        page.extend_from_slice(&table);
        page.extend(std::iter::repeat_n(7u8, body));
        page
    }

    #[test]
    fn whole_pages_one_at_a_time() {
        let (first, second) = (page(300), page(10));
        let mut data = first.clone();
        data.extend_from_slice(&second);
        assert_eq!(next_chunk(&data), Some(first.len()));
        assert_eq!(next_chunk(&data[first.len()..]), Some(second.len()));
        // Not all there yet.
        assert_eq!(next_chunk(&data[..first.len() - 1]), None);
        assert_eq!(next_chunk(&data[..20]), None);
    }

    #[test]
    fn bytes_before_a_page_pass_on_their_own() {
        let mut data = b"junk".to_vec();
        data.extend_from_slice(&page(5));
        assert_eq!(next_chunk(&data), Some(4));
        // No page in sight: all but what could start one.
        assert_eq!(next_chunk(b"abcdefgh"), Some(5));
        assert_eq!(next_chunk(b"abc"), None);
    }
}
