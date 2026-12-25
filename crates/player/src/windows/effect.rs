//! The place where Windows lets us at the sound of a film on its way to the
//! loudspeakers. What is done to it is in `shape`.

use crate::shape::Shape;
use std::{
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER},
        Media::MediaFoundation::*,
    },
    core::{GUID, Ref, Result, implement},
};

/// What has been asked for, shared with the thread that is told.
#[derive(Default)]
pub struct Wish {
    pub clear: AtomicBool,
    /// How many times louder, as the bits of an `f32`.
    pub louder: AtomicU32,
}

#[derive(Default)]
struct Inside {
    kind: Option<IMFMediaType>,
    out: Option<IMFMediaType>,
    shape: Option<Shape>,
    held: Option<IMFSample>,
}

// SAFETY: Windows makes its sounds, and what kind they are, for use on any thread.
unsafe impl Send for Inside {}

#[implement(IMFTransform)]
pub struct Effect {
    wish: Arc<Wish>,
    inside: Mutex<Inside>,
}

impl Effect {
    pub fn new(wish: Arc<Wish>) -> IMFTransform {
        Self { wish, inside: Mutex::default() }.into()
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

/// Sound as plain numbers, of any rate and with any count of loudspeakers.
fn numbers() -> Result<IMFMediaType> {
    // SAFETY: a new object, which is ours.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        Ok(kind)
    }
}

/// How many loudspeakers it is for, and its rate, if it is a kind we can change.
fn sort(kind: &IMFMediaType) -> Result<(usize, u32)> {
    let guid = |key: &GUID| {
        // SAFETY: only reads.
        unsafe { kind.GetGUID(key) }
    };
    if guid(&MF_MT_MAJOR_TYPE)? != MFMediaType_Audio || guid(&MF_MT_SUBTYPE)? != MFAudioFormat_Float {
        return Err(MF_E_INVALIDMEDIATYPE.into());
    }
    // SAFETY: only reads.
    unsafe { Ok((kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize, kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?)) }
}

fn only(stream: u32) -> Result<()> {
    if stream == 0 { Ok(()) } else { Err(MF_E_INVALIDSTREAMNUMBER.into()) }
}

const TEST_ONLY: u32 = MFT_SET_TYPE_TEST_ONLY.0 as u32;
const WHOLE: u32 = (MFT_INPUT_STREAM_WHOLE_SAMPLES.0 | MFT_INPUT_STREAM_PROCESSES_IN_PLACE.0) as u32;
const OURS: u32 = (MFT_OUTPUT_STREAM_WHOLE_SAMPLES.0 | MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0) as u32;

#[allow(clippy::not_unsafe_ptr_arg_deref)] // Windows says what these point at.
impl IMFTransform_Impl for Effect_Impl {
    fn GetStreamLimits(&self, least_in: *mut u32, most_in: *mut u32, least_out: *mut u32, most_out: *mut u32) -> Result<()> {
        for place in [least_in, most_in, least_out, most_out] {
            // SAFETY: Windows gives a place for each number.
            unsafe { place.as_mut() }.map(|place| *place = 1).ok_or(E_POINTER)?;
        }
        Ok(())
    }

    fn GetStreamCount(&self, ins: *mut u32, outs: *mut u32) -> Result<()> {
        for place in [ins, outs] {
            // SAFETY: Windows gives a place for each number.
            unsafe { place.as_mut() }.map(|place| *place = 1).ok_or(E_POINTER)?;
        }
        Ok(())
    }

    fn GetStreamIDs(&self, _: u32, _: *mut u32, _: u32, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetInputStreamInfo(&self, stream: u32, info: *mut MFT_INPUT_STREAM_INFO) -> Result<()> {
        only(stream)?;
        // SAFETY: Windows gives a place for it.
        *unsafe { info.as_mut() }.ok_or(E_POINTER)? = MFT_INPUT_STREAM_INFO { dwFlags: WHOLE, ..Default::default() };
        Ok(())
    }

    fn GetOutputStreamInfo(&self, stream: u32) -> Result<MFT_OUTPUT_STREAM_INFO> {
        only(stream)?;
        Ok(MFT_OUTPUT_STREAM_INFO { dwFlags: OURS, ..Default::default() })
    }

    fn GetAttributes(&self) -> Result<IMFAttributes> {
        Err(E_NOTIMPL.into())
    }

    fn GetInputStreamAttributes(&self, _: u32) -> Result<IMFAttributes> {
        Err(E_NOTIMPL.into())
    }

    fn GetOutputStreamAttributes(&self, _: u32) -> Result<IMFAttributes> {
        Err(E_NOTIMPL.into())
    }

    fn DeleteInputStream(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn AddInputStreams(&self, _: u32, _: *const u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetInputAvailableType(&self, stream: u32, index: u32) -> Result<IMFMediaType> {
        only(stream)?;
        if index > 0 {
            return Err(MF_E_NO_MORE_TYPES.into());
        }
        self.inside().out.clone().map_or_else(numbers, Ok)
    }

    fn GetOutputAvailableType(&self, stream: u32, index: u32) -> Result<IMFMediaType> {
        only(stream)?;
        if index > 0 {
            return Err(MF_E_NO_MORE_TYPES.into());
        }
        self.inside().kind.clone().map_or_else(numbers, Ok)
    }

    fn SetInputType(&self, stream: u32, kind: Ref<IMFMediaType>, flags: u32) -> Result<()> {
        only(stream)?;
        let mut inside = self.inside();
        let kind = kind.cloned();
        let sort = kind.as_ref().map(sort).transpose()?;
        if let (Some(this), Some(other)) = (sort, &inside.out)
            && self::sort(other)? != this
        {
            return Err(MF_E_INVALIDMEDIATYPE.into());
        }
        if flags & TEST_ONLY == 0 {
            inside.shape = sort.map(|(channels, rate)| Shape::new(channels, rate));
            inside.kind = kind;
        }
        Ok(())
    }

    fn SetOutputType(&self, stream: u32, kind: Ref<IMFMediaType>, flags: u32) -> Result<()> {
        only(stream)?;
        let mut inside = self.inside();
        let kind = kind.cloned();
        let sort = kind.as_ref().map(sort).transpose()?;
        if let (Some(this), Some(other)) = (sort, &inside.kind)
            && self::sort(other)? != this
        {
            return Err(MF_E_INVALIDMEDIATYPE.into());
        }
        if flags & TEST_ONLY == 0 {
            inside.out = kind;
        }
        Ok(())
    }

    fn GetInputCurrentType(&self, stream: u32) -> Result<IMFMediaType> {
        only(stream)?;
        self.inside().kind.clone().ok_or_else(|| MF_E_TRANSFORM_TYPE_NOT_SET.into())
    }

    fn GetOutputCurrentType(&self, stream: u32) -> Result<IMFMediaType> {
        only(stream)?;
        self.inside().out.clone().ok_or_else(|| MF_E_TRANSFORM_TYPE_NOT_SET.into())
    }

    fn GetInputStatus(&self, stream: u32) -> Result<u32> {
        only(stream)?;
        Ok(if self.inside().held.is_none() { MFT_INPUT_STATUS_ACCEPT_DATA.0 as u32 } else { 0 })
    }

    fn GetOutputStatus(&self) -> Result<u32> {
        Ok(if self.inside().held.is_some() { MFT_OUTPUT_STATUS_SAMPLE_READY.0 as u32 } else { 0 })
    }

    fn SetOutputBounds(&self, _: i64, _: i64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ProcessEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ProcessMessage(&self, message: MFT_MESSAGE_TYPE, _: usize) -> Result<()> {
        if message == MFT_MESSAGE_COMMAND_FLUSH {
            self.inside().held = None;
        }
        Ok(())
    }

    fn ProcessInput(&self, stream: u32, sample: Ref<IMFSample>, _: u32) -> Result<()> {
        only(stream)?;
        let mut inside = self.inside();
        if inside.kind.is_none() || inside.out.is_none() {
            return Err(MF_E_TRANSFORM_TYPE_NOT_SET.into());
        }
        if inside.held.is_some() {
            return Err(MF_E_NOTACCEPTING.into());
        }
        inside.held = Some(sample.ok()?.clone());
        Ok(())
    }

    fn ProcessOutput(&self, _: u32, count: u32, out: *mut MFT_OUTPUT_DATA_BUFFER, status: *mut u32) -> Result<()> {
        // SAFETY: Windows gives a place for one, as it was told there is one.
        let out = unsafe { out.as_mut() }.filter(|_| count == 1).ok_or(E_INVALIDARG)?;
        let mut inside = self.inside();
        let sample = inside.held.take().ok_or(MF_E_TRANSFORM_NEED_MORE_INPUT)?;
        let shape = inside.shape.as_mut().ok_or(MF_E_TRANSFORM_TYPE_NOT_SET)?;
        // SAFETY: the sound is ours between locking and unlocking, is as long as
        // it says, and Windows keeps such buffers on a boundary of 16 bytes.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length))?;
            if start.cast::<f32>().is_aligned() {
                let sound = std::slice::from_raw_parts_mut(start.cast::<f32>(), length as usize / 4);
                shape.pass(sound, self.wish.clear.load(Relaxed), f32::from_bits(self.wish.louder.load(Relaxed)));
            }
            buffer.Unlock()?;
            if let Some(status) = status.as_mut() {
                *status = 0;
            }
        }
        out.pSample = ManuallyDrop::new(Some(sample));
        out.dwStatus = 0;
        Ok(())
    }
}
