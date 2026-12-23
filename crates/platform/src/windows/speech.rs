//! Speaking and listening with the voices built into Windows. Both work without
//! an internet connection, and no recording is kept.

use crate::Heard;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Speech::{
            ISpPhrase, ISpRecoResult, ISpRecognizer, ISpVoice, SPEI_FALSE_RECOGNITION, SPEI_RECOGNITION,
            SPEI_RESERVED1, SPEI_RESERVED2, SPET_LPARAM_IS_OBJECT, SPEVENT, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPLO_STATIC, SPRS_ACTIVE, SPRST_ACTIVE,
            SpInprocRecognizer, SpMMAudioIn, SpVoice,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        },
    },
    core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR},
};

enum Order {
    Say(String, i32),
    Stop,
}

/// Speaks on its own thread so the screen never freezes while talking.
pub struct Voice {
    orders: Sender<Order>,
    speaking: Arc<AtomicBool>,
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

impl Voice {
    pub fn new() -> Self {
        let (orders, receive) = channel();
        let speaking = Arc::new(AtomicBool::new(false));
        let flag = speaking.clone();
        thread::spawn(move || {
            // Without a working voice the captions still show everything.
            let _ = speak_orders(&receive, &flag);
            flag.store(false, Ordering::Relaxed);
        });
        Self { orders, speaking }
    }

    pub fn say(&self, text: &str, rate: i32) {
        self.speaking.store(true, Ordering::Relaxed);
        if self.orders.send(Order::Say(text.to_owned(), rate)).is_err() {
            self.speaking.store(false, Ordering::Relaxed);
        }
    }

    pub fn stop(&self) {
        let _ = self.orders.send(Order::Stop);
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking.load(Ordering::Relaxed)
    }
}

fn speak_orders(orders: &Receiver<Order>, speaking: &AtomicBool) -> windows::core::Result<()> {
    let start = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    // SAFETY: the voice is created and used on this thread only.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
        loop {
            match orders.recv_timeout(Duration::from_millis(100)) {
                Ok(Order::Say(text, rate)) => {
                    voice.SetRate(rate.clamp(-10, 10))?;
                    voice.Speak(&HSTRING::from(text), start, None)?;
                    speaking.store(true, Ordering::Relaxed);
                }
                Ok(Order::Stop) => voice.Speak(PCWSTR::null(), start, None)?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if speaking.load(Ordering::Relaxed) && finished(&voice) {
                        speaking.store(false, Ordering::Relaxed);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }
}

fn finished(voice: &ISpVoice) -> bool {
    use windows::Win32::Media::Speech::{SPRS_DONE, SPVOICESTATUS};
    let mut status = SPVOICESTATUS::default();
    // SAFETY: fills in the structure we pass. The bookmark text is not requested.
    let asked = unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) };
    asked.is_err() || status.dwRunningState & SPRS_DONE.0 as u32 != 0
}

/// Listens for one sentence. Dropping it stops the microphone.
pub struct Listener {
    heard: Receiver<Heard>,
    stop: Arc<AtomicBool>,
}

impl Listener {
    const LONGEST: Duration = Duration::from_secs(20);

    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (send, heard) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            let result = listen(&stopped, || {
                let _ = send.send(Heard::Ready);
                wake();
            });
            let _ = send.send(match result {
                Ok(Some(words)) => Heard::Words(words),
                Ok(None) => Heard::Nothing,
                Err(_) => Heard::Unavailable(
                    "I can't use the microphone. Please check it is plugged in. You can type instead.".into(),
                ),
            });
            wake();
        });
        Self { heard, stop }
    }

    pub fn poll(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(stop: &AtomicBool, ready: impl Fn()) -> windows::core::Result<Option<String>> {
    // SAFETY: every object is created and used on this thread. Event contents are
    // owned by us once fetched, and are released exactly once below.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let recognizer: ISpRecognizer = CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
        let microphone: IUnknown = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER)?;
        recognizer.SetInput(&microphone, true)?;
        let context = recognizer.CreateRecoContext()?;
        context.SetNotifyWin32Event()?;
        // SAPI requires these two marker bits in every interest mask.
        let interest =
            (1u64 << SPEI_RECOGNITION.0) | (1 << SPEI_FALSE_RECOGNITION.0) 
                | (1 << SPEI_RESERVED1.0)
                | (1 << SPEI_RESERVED2.0);
        context.SetInterest(interest, interest)?;
        let grammar = context.CreateGrammar(1)?;
        grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
        grammar.SetDictationState(SPRS_ACTIVE)?;
        recognizer.SetRecoState(SPRST_ACTIVE)?;
        ready();

        let deadline = Instant::now() + Listener::LONGEST;
        while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
            let _ = context.WaitForNotifyEvent(200);
            loop {
                let mut event = SPEVENT::default();
                let mut fetched = 0;
                context.GetEvents(1, &mut event, &mut fetched)?;
                if fetched == 0 {
                    break;
                }
                // The low half is the event, the high half says what lParam holds.
                let (id, holds) = (event._bitfield & 0xffff, event._bitfield >> 16);
                if holds != SPET_LPARAM_IS_OBJECT.0 || event.lParam.0 == 0 {
                    continue;
                }
                let object = IUnknown::from_raw(event.lParam.0 as *mut _);
                if id == SPEI_RECOGNITION.0 {
                    let text = phrase_text(&object.cast::<ISpRecoResult>()?.cast()?)?;
                    if !text.trim().is_empty() {
                        return Ok(Some(text));
                    }
                }
            }
        }
        Ok(None)
    }
}

fn phrase_text(phrase: &ISpPhrase) -> windows::core::Result<String> {
    const WHOLE_PHRASE: u32 = u32::MAX;
    let mut text = PWSTR::null();
    // SAFETY: Windows allocates the text, which we copy and then free.
    unsafe {
        phrase.GetText(WHOLE_PHRASE, WHOLE_PHRASE, true, &mut text, None)?;
        let words = if text.is_null() { String::new() } else { text.to_string().unwrap_or_default() };
        CoTaskMemFree(Some(text.0.cast()));
        Ok(words)
    }
}
