//! Hands a song on a music disc to Windows as something it can read.

use companion_disc::Wave;
use std::{
    ffi::c_void,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};
use windows::{
    Win32::{
        Foundation::{E_NOTIMPL, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION, STG_E_INVALIDPOINTER, STG_E_READFAULT},
        System::Com::{ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET},
    },
    core::{HRESULT, Ref, Result, implement},
};

#[implement(IStream)]
struct Song(Mutex<Wave>);

pub fn stream(path: &Path) -> Result<IStream> {
    Ok(Song(Mutex::new(companion_disc::open(path)?)).into())
}

impl Song {
    fn wave(&self) -> MutexGuard<'_, Wave> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ISequentialStream_Impl for Song_Impl {
    fn Read(&self, into: *mut c_void, room: u32, count: *mut u32) -> HRESULT {
        if into.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        // SAFETY: Windows gives a place with this much room.
        let into = unsafe {
            into.write_bytes(0, room as usize);
            std::slice::from_raw_parts_mut(into.cast::<u8>(), room as usize)
        };
        let (mut wave, mut done, mut code) = (self.wave(), 0, S_OK);
        // Less than was asked for means the end, so it is filled when it can be.
        while done < into.len() {
            match wave.read(&mut into[done..]) {
                Ok(0) => {
                    code = S_FALSE;
                    break;
                }
                Ok(more) => done += more,
                Err(_) => {
                    code = STG_E_READFAULT;
                    break;
                }
            }
        }
        if !count.is_null() {
            // SAFETY: Windows gives a place for the number, or nothing.
            unsafe { count.write(done as u32) };
        }
        code
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Song_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let to = match from {
            STREAM_SEEK_SET => SeekFrom::Start(by.try_into().map_err(|_| STG_E_INVALIDFUNCTION)?),
            STREAM_SEEK_CUR => SeekFrom::Current(by),
            STREAM_SEEK_END => SeekFrom::End(by),
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let at = self.wave().seek(to).map_err(|_| STG_E_INVALIDFUNCTION)?;
        if !now.is_null() {
            // SAFETY: Windows gives a place for the number, or nothing.
            unsafe { now.write(at) };
        }
        Ok(())
    }

    fn Stat(&self, about: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if about.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        // SAFETY: Windows gives a place for it.
        unsafe { about.write(STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.wave().length(), ..Default::default() }) };
        Ok(())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Revert(&self) -> Result<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_disc::{Drive, PIECE};
    use windows::Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    /// A drive where every piece is full of its own number.
    struct Pretend;

    impl Drive for Pretend {
        fn read(&mut self, at: u32, into: &mut [u8]) -> std::io::Result<()> {
            into.chunks_mut(PIECE).zip(at..).for_each(|(piece, number)| piece.fill(number as u8));
            Ok(())
        }

        fn is_there(&mut self) -> bool {
            true
        }
    }

    #[test]
    fn windows_hears_every_piece_of_a_song() {
        let song = companion_disc::Song { number: 1, start: 7, pieces: 750, title: String::new(), by: String::new() };
        let stream: IStream = Song(Mutex::new(Wave::new(Pretend, &song))).into();
        let mut sound = Vec::new();
        // SAFETY: made, read and let go of on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let reader = MFCreateSourceReaderFromByteStream(&MFCreateMFByteStreamOnStream(&stream).unwrap(), None).unwrap();
            loop {
                let (mut flags, mut sample) = (0, None);
                reader.ReadSample(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0, None, Some(&mut flags), None, Some(&mut sample)).unwrap();
                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer().unwrap();
                    let (mut bytes, mut length) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut bytes, None, Some(&mut length)).unwrap();
                    sound.extend_from_slice(std::slice::from_raw_parts(bytes, length as usize));
                    buffer.Unlock().unwrap();
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
        }
        assert_eq!(sound.len(), 750 * PIECE);
        assert!(sound.chunks(PIECE).zip(7u32..).all(|(piece, number)| piece.iter().all(|byte| *byte == number as u8)));
    }
}
