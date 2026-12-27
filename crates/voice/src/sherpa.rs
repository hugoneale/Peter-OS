//! The speech library on Windows. The `sherpa-onnx` crate has no build for our
//! compiler, so the official DLLs are loaded while the program runs. This offers
//! just the parts of that crate which `mouth.rs` and `ears.rs` use, under the same names.

use std::{
    ffi::{CStr, CString, c_char, c_void},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr, slice,
    sync::OnceLock,
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{PCSTR, PCWSTR, w},
};

/// The structs of `c-api.h` from sherpa-onnx 2.0.4, in the same order. Only pointers and
/// numbers, so all zeros is a valid value, which the library reads as "use the usual one".
mod c {
    use std::ffi::c_char;
    type Text = *const c_char;

    #[repr(C)]
    pub struct FeatureConfig { pub sample_rate: i32, pub feature_dim: i32 }
    #[repr(C)]
    pub struct OfflineCtcFstDecoderConfig { pub graph: Text, pub max_active: i32 }
    #[repr(C)]
    pub struct HomophoneReplacerConfig { pub dict_dir: Text, pub lexicon: Text, pub rule_fsts: Text }
    #[repr(C)]
    pub struct OfflineTransducerModelConfig { pub encoder: Text, pub decoder: Text, pub joiner: Text }
    /// The shape of the paraformer, NeMo CTC, TDNN, Dolphin, Zipformer CTC, WeNet CTC,
    /// omnilingual, MedASR, FireRed CTC, w2v-BERT and Kaldi settings: one file name each.
    #[repr(C)]
    pub struct OneFile { pub model: Text }
    #[repr(C)]
    pub struct OfflineWhisperModelConfig {
        pub encoder: Text, pub decoder: Text, pub language: Text, pub task: Text,
        pub tail_paddings: i32, pub enable_token_timestamps: i32, pub enable_segment_timestamps: i32,
    }
    #[repr(C)]
    pub struct OfflineCanaryModelConfig { pub encoder: Text, pub decoder: Text, pub src_lang: Text, pub tgt_lang: Text, pub use_pnc: i32 }
    #[repr(C)]
    pub struct OfflineCohereTranscribeModelConfig { pub encoder: Text, pub decoder: Text, pub language: Text, pub use_punct: i32, pub use_itn: i32 }
    #[repr(C)]
    pub struct OfflineFireRedAsrModelConfig { pub encoder: Text, pub decoder: Text }
    #[repr(C)]
    pub struct OfflineMoonshineModelConfig { pub preprocessor: Text, pub encoder: Text, pub uncached_decoder: Text, pub cached_decoder: Text, pub merged_decoder: Text }
    #[repr(C)]
    pub struct OfflineLMConfig { pub model: Text, pub scale: f32 }
    #[repr(C)]
    pub struct OfflineSenseVoiceModelConfig { pub model: Text, pub language: Text, pub use_itn: i32 }
    #[repr(C)]
    pub struct OfflineFunASRNanoModelConfig {
        pub encoder_adaptor: Text, pub llm: Text, pub embedding: Text, pub tokenizer: Text, pub system_prompt: Text, pub user_prompt: Text,
        pub max_new_tokens: i32, pub temperature: f32, pub top_p: f32, pub seed: i32, pub language: Text, pub itn: i32, pub hotwords: Text,
    }
    #[repr(C)]
    pub struct OfflineQwen3ASRModelConfig {
        pub conv_frontend: Text, pub encoder: Text, pub decoder: Text, pub tokenizer: Text,
        pub max_total_len: i32, pub max_new_tokens: i32, pub temperature: f32, pub top_p: f32, pub seed: i32, pub hotwords: Text,
    }
    #[repr(C)]
    pub struct OfflineModelConfig {
        pub transducer: OfflineTransducerModelConfig, pub paraformer: OneFile, pub nemo_ctc: OneFile, pub whisper: OfflineWhisperModelConfig, pub tdnn: OneFile,
        pub tokens: Text, pub num_threads: i32, pub debug: i32, pub provider: Text, pub model_type: Text, pub modeling_unit: Text, pub bpe_vocab: Text, pub telespeech_ctc: Text,
        pub sense_voice: OfflineSenseVoiceModelConfig, pub moonshine: OfflineMoonshineModelConfig, pub fire_red_asr: OfflineFireRedAsrModelConfig, pub dolphin: OneFile,
        pub zipformer_ctc: OneFile, pub canary: OfflineCanaryModelConfig, pub wenet_ctc: OneFile, pub omnilingual: OneFile, pub medasr: OneFile,
        pub funasr_nano: OfflineFunASRNanoModelConfig, pub fire_red_asr_ctc: OneFile, pub qwen3_asr: OfflineQwen3ASRModelConfig,
        pub cohere_transcribe: OfflineCohereTranscribeModelConfig, pub w2v_bert_ctc: OneFile, pub kaldi: OneFile,
    }
    #[repr(C)]
    pub struct OfflineRecognizerConfig {
        pub feat_config: FeatureConfig, pub model_config: OfflineModelConfig, pub lm_config: OfflineLMConfig, pub decoding_method: Text, pub max_active_paths: i32,
        pub hotwords_file: Text, pub hotwords_score: f32, pub rule_fsts: Text, pub rule_fars: Text, pub blank_penalty: f32,
        pub hr: HomophoneReplacerConfig, pub ctc_fst_decoder_config: OfflineCtcFstDecoderConfig,
    }
    /// Only the start of it, which is all that is read. The library owns and frees the whole.
    #[repr(C)]
    pub struct OfflineRecognizerResult { pub text: Text }

    #[repr(C)]
    pub struct SileroVadModelConfig { pub model: Text, pub threshold: f32, pub min_silence_duration: f32, pub min_speech_duration: f32, pub window_size: i32, pub max_speech_duration: f32 }
    /// Ten VAD has the same shape as Silero.
    #[repr(C)]
    pub struct VadModelConfig { pub silero_vad: SileroVadModelConfig, pub sample_rate: i32, pub num_threads: i32, pub provider: Text, pub debug: i32, pub ten_vad: SileroVadModelConfig }
    #[repr(C)]
    pub struct SpeechSegment { pub start: i64, pub samples: *mut f32, pub n: i32 }

    #[repr(C)]
    pub struct OfflineTtsVitsModelConfig { pub model: Text, pub lexicon: Text, pub tokens: Text, pub data_dir: Text, pub noise_scale: f32, pub noise_scale_w: f32, pub length_scale: f32, pub dict_dir: Text }
    #[repr(C)]
    pub struct OfflineTtsMatchaModelConfig { pub acoustic_model: Text, pub vocoder: Text, pub lexicon: Text, pub tokens: Text, pub data_dir: Text, pub noise_scale: f32, pub length_scale: f32, pub dict_dir: Text }
    #[repr(C)]
    pub struct OfflineTtsKokoroModelConfig { pub model: Text, pub voices: Text, pub tokens: Text, pub data_dir: Text, pub length_scale: f32, pub dict_dir: Text, pub lexicon: Text, pub lang: Text }
    #[repr(C)]
    pub struct OfflineTtsKittenModelConfig { pub model: Text, pub voices: Text, pub tokens: Text, pub data_dir: Text, pub length_scale: f32, pub lexicon: Text }
    #[repr(C)]
    pub struct OfflineTtsZipvoiceModelConfig {
        pub tokens: Text, pub encoder: Text, pub decoder: Text, pub vocoder: Text, pub data_dir: Text, pub lexicon: Text,
        pub feat_scale: f32, pub t_shift: f32, pub target_rms: f32, pub guidance_scale: f32,
    }
    #[repr(C)]
    pub struct OfflineTtsPocketModelConfig {
        pub lm_flow: Text, pub lm_main: Text, pub encoder: Text, pub decoder: Text, pub text_conditioner: Text, pub vocab_json: Text, pub token_scores_json: Text,
        pub voice_embedding_cache_capacity: i32,
    }
    #[repr(C)]
    pub struct OfflineTtsSupertonicModelConfig { pub duration_predictor: Text, pub text_encoder: Text, pub vector_estimator: Text, pub vocoder: Text, pub tts_json: Text, pub unicode_indexer: Text, pub voice_style: Text }
    #[repr(C)]
    pub struct OfflineTtsModelConfig {
        pub vits: OfflineTtsVitsModelConfig, pub num_threads: i32, pub debug: i32, pub provider: Text, pub matcha: OfflineTtsMatchaModelConfig,
        pub kokoro: OfflineTtsKokoroModelConfig, pub kitten: OfflineTtsKittenModelConfig, pub zipvoice: OfflineTtsZipvoiceModelConfig,
        pub pocket: OfflineTtsPocketModelConfig, pub supertonic: OfflineTtsSupertonicModelConfig,
    }
    #[repr(C)]
    pub struct OfflineTtsConfig { pub model: OfflineTtsModelConfig, pub rule_fsts: Text, pub max_num_sentences: i32, pub rule_fars: Text, pub silence_scale: f32 }
    #[repr(C)]
    pub struct GeneratedAudio { pub samples: *const f32, pub n: i32, pub sample_rate: i32 }
    #[repr(C)]
    pub struct GenerationConfig {
        pub silence_scale: f32, pub speed: f32, pub sid: i32, pub reference_audio: *const f32, pub reference_audio_len: i32, pub reference_sample_rate: i32,
        pub reference_text: Text, pub num_steps: i32, pub extra: Text, pub phoneme_codepoints: *const i32, pub phoneme_codepoints_lens: *const i32,
        pub phoneme_codepoints_num_sentences: i32, pub tokens: *const Text, pub tokens_lens: *const i32, pub tokens_num_sentences: i32,
    }
    #[repr(C)]
    pub struct ResampleOut { pub samples: *const f32, pub n: i32 }
}

/// Lists each function that is needed once, and looks them all up together.
macro_rules! functions {
    ($($name:ident = $symbol:literal: fn($($given:ty),*) $(-> $back:ty)?;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($given),*) $(-> $back)?,)* }

        impl Api {
            fn find(library: HMODULE) -> Option<Self> {
                Some(Self { $($name: {
                    // SAFETY: the library is loaded, and the name ends with a zero.
                    let found = unsafe { GetProcAddress(library, PCSTR(concat!($symbol, "\0").as_ptr())) }?;
                    // SAFETY: this is the signature `c-api.h` gives the function of this name.
                    unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn($($given),*) $(-> $back)?>(found) }
                },)* })
            }
        }
    };
}

functions! {
    create_resampler = "SherpaOnnxCreateLinearResampler": fn(i32, i32, f32, i32) -> *const c_void;
    destroy_resampler = "SherpaOnnxDestroyLinearResampler": fn(*const c_void);
    resample = "SherpaOnnxLinearResamplerResample": fn(*const c_void, *const f32, i32, i32) -> *const c::ResampleOut;
    free_resampled = "SherpaOnnxLinearResamplerResampleFree": fn(*const c::ResampleOut);
    create_tts = "SherpaOnnxCreateOfflineTts": fn(*const c::OfflineTtsConfig) -> *const c_void;
    destroy_tts = "SherpaOnnxDestroyOfflineTts": fn(*const c_void);
    generate = "SherpaOnnxOfflineTtsGenerateWithConfig": fn(*const c_void, *const c_char, *const c::GenerationConfig, *const c_void, *mut c_void) -> *const c::GeneratedAudio;
    destroy_audio = "SherpaOnnxDestroyOfflineTtsGeneratedAudio": fn(*const c::GeneratedAudio);
    create_detector = "SherpaOnnxCreateVoiceActivityDetector": fn(*const c::VadModelConfig, f32) -> *const c_void;
    destroy_detector = "SherpaOnnxDestroyVoiceActivityDetector": fn(*const c_void);
    accept = "SherpaOnnxVoiceActivityDetectorAcceptWaveform": fn(*const c_void, *const f32, i32);
    empty = "SherpaOnnxVoiceActivityDetectorEmpty": fn(*const c_void) -> i32;
    detected = "SherpaOnnxVoiceActivityDetectorDetected": fn(*const c_void) -> i32;
    front = "SherpaOnnxVoiceActivityDetectorFront": fn(*const c_void) -> *const c::SpeechSegment;
    pop = "SherpaOnnxVoiceActivityDetectorPop": fn(*const c_void);
    reset = "SherpaOnnxVoiceActivityDetectorReset": fn(*const c_void);
    destroy_segment = "SherpaOnnxDestroySpeechSegment": fn(*const c::SpeechSegment);
    create_recogniser = "SherpaOnnxCreateOfflineRecognizer": fn(*const c::OfflineRecognizerConfig) -> *const c_void;
    destroy_recogniser = "SherpaOnnxDestroyOfflineRecognizer": fn(*const c_void);
    create_stream = "SherpaOnnxCreateOfflineStream": fn(*const c_void) -> *const c_void;
    destroy_stream = "SherpaOnnxDestroyOfflineStream": fn(*const c_void);
    accept_stream = "SherpaOnnxAcceptWaveformOffline": fn(*const c_void, i32, *const f32, i32);
    decode = "SherpaOnnxDecodeOfflineStream": fn(*const c_void, *const c_void);
    result = "SherpaOnnxGetOfflineStreamResult": fn(*const c_void) -> *const c::OfflineRecognizerResult;
    destroy_result = "SherpaOnnxDestroyOfflineRecognizerResult": fn(*const c::OfflineRecognizerResult);
}

static API: OnceLock<Option<Api>> = OnceLock::new();

/// Loads the DLLs in `folder`, once. False if Windows or security software will not allow it.
pub fn load(folder: &Path) -> bool {
    API.get_or_init(|| open(folder)).is_some()
}

fn open(folder: &Path) -> Option<Api> {
    let folder = std::path::absolute(folder).ok()?;
    let library = |name: &str| {
        let path: Vec<u16> = folder.join(name).as_os_str().encode_wide().chain([0]).collect();
        // Looks for what the DLL needs beside it and in Windows, and nowhere else.
        // SAFETY: the path ends with a zero and outlives the call. The file is one we
        // downloaded and checked against its fingerprint.
        unsafe { LoadLibraryExW(PCWSTR(path.as_ptr()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
    };
    let runtime = library("onnxruntime.dll")?;
    // Windows has its own older onnxruntime.dll. Had something else in the program loaded
    // it first, the speech library would be joined to that one and crash.
    // SAFETY: the name is a fixed string ending with a zero.
    if unsafe { GetModuleHandleW(w!("onnxruntime.dll")) }.ok()? != runtime {
        return None;
    }
    // Never unloaded: the functions are used until the program ends.
    Api::find(library("sherpa-onnx-c-api.dll")?)
}

fn api() -> Option<&'static Api> {
    API.get()?.as_ref()
}

/// The strings must live as long as the pointer that is returned into them is used.
fn text(value: &Option<String>, keep: &mut Vec<CString>) -> *const c_char {
    let Some(value) = value.as_ref().and_then(|value| CString::new(value.as_str()).ok()) else { return ptr::null() };
    let pointer = value.as_ptr();
    keep.push(value);
    pointer
}

fn zeroed<T>() -> T {
    // SAFETY: only used for the structs in `c`, which hold nothing but pointers and numbers.
    unsafe { std::mem::zeroed() }
}

/// # Safety
/// `samples` must be null or point to `n` numbers that outlive the slice.
unsafe fn sound<'a>(samples: *const f32, n: i32) -> &'a [f32] {
    if samples.is_null() || n <= 0 {
        return &[];
    }
    // SAFETY: the caller promises that there are `n` numbers here.
    unsafe { slice::from_raw_parts(samples, n as usize) }
}

/// Something the library made, with the function that gives it back.
struct Owned<T> {
    pointer: *const T,
    destroy: unsafe extern "C" fn(*const T),
}

impl<T> Owned<T> {
    fn new(pointer: *const T, destroy: unsafe extern "C" fn(*const T)) -> Option<Self> {
        (!pointer.is_null()).then_some(Self { pointer, destroy })
    }
}

impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        // SAFETY: the pointer came from the library, is not null and is given back only here.
        unsafe { (self.destroy)(self.pointer) }
    }
}

// ---- Changing the sample rate ----------------------------------------------

pub struct LinearResampler {
    api: &'static Api,
    made: Owned<c_void>,
}

impl LinearResampler {
    pub fn create(from: i32, to: i32) -> Option<Self> {
        let api = api()?;
        let cutoff = 0.99 * 0.5 * from.min(to) as f32;
        // SAFETY: plain numbers.
        let made = unsafe { (api.create_resampler)(from, to, cutoff, 6) };
        Some(Self { api, made: Owned::new(made, api.destroy_resampler)? })
    }

    pub fn resample(&self, samples: &[f32], flush: bool) -> Vec<f32> {
        // SAFETY: the resampler is alive, and the length is that of the slice.
        let out = unsafe { (self.api.resample)(self.made.pointer, samples.as_ptr(), samples.len() as i32, flush.into()) };
        let Some(out) = Owned::new(out, self.api.free_resampled) else { return Vec::new() };
        // SAFETY: the result is alive until `out` is dropped, after the copy.
        unsafe { sound((*out.pointer).samples, (*out.pointer).n) }.to_vec()
    }
}

// ---- Speaking --------------------------------------------------------------

#[derive(Default)]
pub struct OfflineTtsKokoroModelConfig {
    pub model: Option<String>,
    pub voices: Option<String>,
    pub tokens: Option<String>,
    pub lexicon: Option<String>,
    pub length_scale: f32,
}

#[derive(Default)]
pub struct OfflineTtsModelConfig {
    pub kokoro: OfflineTtsKokoroModelConfig,
    pub num_threads: i32,
}

#[derive(Default)]
pub struct OfflineTtsConfig {
    pub model: OfflineTtsModelConfig,
}

pub struct GenerationConfig {
    pub silence_scale: f32,
    pub speed: f32,
    pub sid: i32,
    pub num_steps: i32,
    pub phoneme_codepoints: Option<Vec<Vec<i32>>>,
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self { silence_scale: 0.2, speed: 1.0, sid: 0, num_steps: 5, phoneme_codepoints: None }
    }
}

pub struct OfflineTts {
    api: &'static Api,
    made: Owned<c_void>,
}

impl OfflineTts {
    pub fn create(config: &OfflineTtsConfig) -> Option<Self> {
        let api = api()?;
        let mut keep = Vec::new();
        let mut plain: c::OfflineTtsConfig = zeroed();
        plain.model.num_threads = config.model.num_threads;
        let (from, to) = (&config.model.kokoro, &mut plain.model.kokoro);
        to.model = text(&from.model, &mut keep);
        to.voices = text(&from.voices, &mut keep);
        to.tokens = text(&from.tokens, &mut keep);
        to.lexicon = text(&from.lexicon, &mut keep);
        to.length_scale = from.length_scale;
        // SAFETY: the struct and the strings it points to live until the call returns.
        let made = unsafe { (api.create_tts)(&plain) };
        Some(Self { api, made: Owned::new(made, api.destroy_tts)? })
    }

    /// The progress callback of the real crate is not offered, as nothing here uses it.
    pub fn generate_with_config<F>(&self, words: &str, config: &GenerationConfig, _: Option<F>) -> Option<GeneratedAudio> {
        let words = CString::new(words).ok()?;
        let sentences = config.phoneme_codepoints.as_deref().unwrap_or_default();
        // The library takes one long list, and the length of each sentence.
        let codes = sentences.concat();
        let lengths: Vec<i32> = sentences.iter().map(|sentence| sentence.len() as i32).collect();
        let mut plain: c::GenerationConfig = zeroed();
        (plain.silence_scale, plain.speed, plain.sid, plain.num_steps) = (config.silence_scale, config.speed, config.sid, config.num_steps);
        plain.extra = c"{}".as_ptr();
        if !codes.is_empty() {
            (plain.phoneme_codepoints, plain.phoneme_codepoints_lens) = (codes.as_ptr(), lengths.as_ptr());
            plain.phoneme_codepoints_num_sentences = lengths.len() as i32;
        }
        // SAFETY: the voice is alive, everything pointed to lives until the call returns,
        // and no callback is given.
        let audio = unsafe { (self.api.generate)(self.made.pointer, words.as_ptr(), &plain, ptr::null(), ptr::null_mut()) };
        Some(GeneratedAudio(Owned::new(audio, self.api.destroy_audio)?))
    }
}

pub struct GeneratedAudio(Owned<c::GeneratedAudio>);

impl GeneratedAudio {
    pub fn samples(&self) -> &[f32] {
        // SAFETY: the audio is alive as long as `self`, and the slice borrows `self`.
        unsafe { sound((*self.0.pointer).samples, (*self.0.pointer).n) }
    }

    pub fn sample_rate(&self) -> i32 {
        // SAFETY: the audio is alive as long as `self`.
        unsafe { (*self.0.pointer).sample_rate }
    }
}

// ---- Noticing speech -------------------------------------------------------

#[derive(Default)]
pub struct SileroVadModelConfig {
    pub model: Option<String>,
    pub threshold: f32,
    pub min_silence_duration: f32,
    pub min_speech_duration: f32,
    pub window_size: i32,
    pub max_speech_duration: f32,
}

#[derive(Default)]
pub struct VadModelConfig {
    pub silero_vad: SileroVadModelConfig,
    pub sample_rate: i32,
    pub num_threads: i32,
}

pub struct VoiceActivityDetector {
    api: &'static Api,
    made: Owned<c_void>,
}

impl VoiceActivityDetector {
    pub fn create(config: &VadModelConfig, buffer_seconds: f32) -> Option<Self> {
        let api = api()?;
        let mut keep = Vec::new();
        let mut plain: c::VadModelConfig = zeroed();
        (plain.sample_rate, plain.num_threads) = (config.sample_rate, config.num_threads);
        let (from, to) = (&config.silero_vad, &mut plain.silero_vad);
        to.model = text(&from.model, &mut keep);
        (to.threshold, to.window_size) = (from.threshold, from.window_size);
        (to.min_silence_duration, to.min_speech_duration, to.max_speech_duration) = (from.min_silence_duration, from.min_speech_duration, from.max_speech_duration);
        // SAFETY: the struct and the strings it points to live until the call returns.
        let made = unsafe { (api.create_detector)(&plain, buffer_seconds) };
        Some(Self { api, made: Owned::new(made, api.destroy_detector)? })
    }

    pub fn accept_waveform(&self, samples: &[f32]) {
        // SAFETY: the detector is alive, and the length is that of the slice.
        unsafe { (self.api.accept)(self.made.pointer, samples.as_ptr(), samples.len() as i32) }
    }

    pub fn detected(&self) -> bool {
        // SAFETY: the detector is alive.
        unsafe { (self.api.detected)(self.made.pointer) != 0 }
    }

    pub fn front(&self) -> Option<SpeechSegment> {
        // SAFETY: the detector is alive.
        if unsafe { (self.api.empty)(self.made.pointer) } != 0 {
            return None;
        }
        // SAFETY: the detector is alive and has something waiting.
        let segment = unsafe { (self.api.front)(self.made.pointer) };
        Some(SpeechSegment(Owned::new(segment, self.api.destroy_segment)?))
    }

    pub fn pop(&self) {
        // SAFETY: the detector is alive.
        unsafe { (self.api.pop)(self.made.pointer) }
    }

    pub fn reset(&self) {
        // SAFETY: the detector is alive.
        unsafe { (self.api.reset)(self.made.pointer) }
    }
}

pub struct SpeechSegment(Owned<c::SpeechSegment>);

impl SpeechSegment {
    pub fn samples(&self) -> &[f32] {
        // SAFETY: the segment is our own copy, alive as long as `self`.
        unsafe { sound((*self.0.pointer).samples, (*self.0.pointer).n) }
    }
}

// ---- Writing down the words ------------------------------------------------

#[derive(Default)]
pub struct OfflineMoonshineModelConfig {
    pub encoder: Option<String>,
    pub merged_decoder: Option<String>,
}

#[derive(Default)]
pub struct OfflineModelConfig {
    pub moonshine: OfflineMoonshineModelConfig,
    pub tokens: Option<String>,
    pub num_threads: i32,
}

#[derive(Default)]
pub struct OfflineRecognizerConfig {
    pub model_config: OfflineModelConfig,
}

pub struct OfflineRecognizer {
    api: &'static Api,
    made: Owned<c_void>,
}

impl OfflineRecognizer {
    pub fn create(config: &OfflineRecognizerConfig) -> Option<Self> {
        let api = api()?;
        let mut keep = Vec::new();
        let mut plain: c::OfflineRecognizerConfig = zeroed();
        plain.feat_config = c::FeatureConfig { sample_rate: 16_000, feature_dim: 80 };
        plain.max_active_paths = 4;
        let (from, to) = (&config.model_config, &mut plain.model_config);
        to.num_threads = from.num_threads;
        to.tokens = text(&from.tokens, &mut keep);
        to.moonshine.encoder = text(&from.moonshine.encoder, &mut keep);
        to.moonshine.merged_decoder = text(&from.moonshine.merged_decoder, &mut keep);
        // SAFETY: the struct and the strings it points to live until the call returns.
        let made = unsafe { (api.create_recogniser)(&plain) };
        Some(Self { api, made: Owned::new(made, api.destroy_recogniser)? })
    }

    pub fn create_stream(&self) -> OfflineStream {
        // SAFETY: the recogniser is alive.
        let made = unsafe { (self.api.create_stream)(self.made.pointer) };
        OfflineStream { api: self.api, made: Owned::new(made, self.api.destroy_stream) }
    }

    pub fn decode(&self, stream: &OfflineStream) {
        if let Some(stream) = &stream.made {
            // SAFETY: both are alive, and the stream came from this kind of recogniser.
            unsafe { (self.api.decode)(self.made.pointer, stream.pointer) }
        }
    }
}

pub struct OfflineStream {
    api: &'static Api,
    made: Option<Owned<c_void>>,
}

pub struct OfflineRecognizerResult {
    pub text: String,
}

impl OfflineStream {
    pub fn accept_waveform(&self, rate: i32, samples: &[f32]) {
        if let Some(stream) = &self.made {
            // SAFETY: the stream is alive, and the length is that of the slice.
            unsafe { (self.api.accept_stream)(stream.pointer, rate, samples.as_ptr(), samples.len() as i32) }
        }
    }

    pub fn get_result(&self) -> Option<OfflineRecognizerResult> {
        // SAFETY: the stream is alive.
        let result = unsafe { (self.api.result)(self.made.as_ref()?.pointer) };
        let result = Owned::new(result, self.api.destroy_result)?;
        // SAFETY: the result is alive until it is dropped, after the copy.
        let words = unsafe { (*result.pointer).text };
        // SAFETY: when it is there, it is a string ending with a zero.
        let text = (!words.is_null()).then(|| unsafe { CStr::from_ptr(words) }.to_string_lossy().into_owned())?;
        Some(OfflineRecognizerResult { text })
    }
}
