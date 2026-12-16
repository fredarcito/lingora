//! Capture of the Mac's audio without BlackHole, with Core Audio's
//! "process taps" (macOS 14.2+).
//!
//! A global tap copies what plays on the Mac, except the excluded processes:
//! Lingora itself is excluded, so its translated voice never gets back into
//! the capture. The tap is read through a private aggregate device
//! (only this app sees it). Gemini Listen can monitor a selected app or
//! the whole tap through its own output mixer. The first time macOS asks for the "System Audio Recording"
//! permission; without it the tap delivers silence, not an error.
//!
//! `AudioHardwareCreateProcessTap` and `CATapDescription` are looked up at run
//! time: linking them directly would keep the app from opening on macOS 14.0/14.1.

use crate::error::{Error, Result};

/// Samples per block delivered to the UI: the same as its ScriptProcessor.
pub const BLOCK_FRAMES: usize = 4096;

/// Whether this Mac allows capturing the system audio without BlackHole.
pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        imp::supported()
    }
    #[cfg(windows)]
    {
        imp::supported()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// A capture in progress; it stops when dropped.
pub struct Capture {
    #[cfg(any(target_os = "macos", windows))]
    _inner: imp::Tap,
    pub sample_rate: u32,
}

/// Starts capturing. `on_block` receives mono blocks of `BLOCK_FRAMES`
/// samples at `sample_rate`, from a thread of its own.
pub fn start(on_block: impl Fn(Vec<f32>) + Send + 'static) -> Result<Capture> {
    #[cfg(any(target_os = "macos", windows))]
    {
        #[cfg(target_os = "macos")]
        let (tap, sample_rate) = imp::Tap::start(Box::new(on_block), true, BLOCK_FRAMES, None, "")?;
        #[cfg(windows)]
        let (tap, sample_rate) = imp::Tap::start(Box::new(on_block))?;
        Ok(Capture { _inner: tap, sample_rate })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = on_block;
        Err(Error::Audio("solo macOS por ahora".into()))
    }
}

/// App bundle IDs currently producing audio, for the optional Listen source filter.
#[tauri::command]
pub fn live_sources() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let mut apps: Vec<_> = imp::playing_apps().into_iter().map(|(_, app)| app).collect();
        apps.sort();
        apps.dedup();
        apps
    }
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// The original is monitored locally in stereo. Gemini receives the same
/// full-level mono signal regardless of the monitoring controls.
#[cfg(target_os = "macos")]
pub fn start_listen(
    on_block: impl Fn(Vec<f32>) + Send + 'static,
    monitor: Option<std::sync::Arc<crate::audio::mix::Monitor>>,
    app: &str,
) -> Result<Capture> {
    let (tap, sample_rate) = imp::Tap::start(Box::new(on_block), true, BLOCK_FRAMES, monitor, app)?;
    Ok(Capture { _inner: tap, sample_rate })
}

/// Captures everything that plays on the Mac, Lingora included: the echo
/// canceller's reference (`echo_cancel.rs`). `on_chunk` gets mono chunks as
/// they arrive (a few ms each), not `BLOCK_FRAMES` blocks.
#[cfg(target_os = "macos")]
pub fn start_reference(on_chunk: impl Fn(Vec<f32>) + Send + 'static) -> Result<Capture> {
    let (tap, sample_rate) = imp::Tap::start(Box::new(on_chunk), false, 1, None, "")?;
    Ok(Capture { _inner: tap, sample_rate })
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use coreaudio_sys::*;
    use std::ffi::{c_char, c_void, CString};
    use std::sync::mpsc;

    use crate::objc::{class, msg, objc_autoreleasePoolPop, objc_autoreleasePoolPush, Id};

    type CreateTap = unsafe extern "C" fn(Id, *mut AudioObjectID) -> OSStatus;
    type DestroyTap = unsafe extern "C" fn(AudioObjectID) -> OSStatus;

    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;

    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    fn symbol(name: &str) -> *mut c_void {
        let name = CString::new(name).expect("nombre sin ceros");
        unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) }
    }

    pub fn supported() -> bool {
        !symbol("AudioHardwareCreateProcessTap").is_null() && !class("CATapDescription").is_null()
    }

    fn address(selector: u32) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        }
    }

    fn get<T: Copy>(id: AudioObjectID, selector: u32, init: T) -> Option<T> {
        let addr = address(selector);
        let mut value = init;
        let mut size = std::mem::size_of::<T>() as u32;
        let st = unsafe {
            AudioObjectGetPropertyData(id, &addr, 0, std::ptr::null(), &mut size, &mut value as *mut T as *mut c_void)
        };
        (st == 0).then_some(value)
    }

    /// The Core Audio object of this process, to exclude it from the tap.
    fn own_process_object() -> Option<AudioObjectID> {
        let addr = address(kAudioHardwarePropertyTranslatePIDToProcessObject);
        let pid = std::process::id() as i32;
        let mut object: AudioObjectID = kAudioObjectUnknown;
        let mut size = std::mem::size_of::<AudioObjectID>() as u32;
        let st = unsafe {
            AudioObjectGetPropertyData(
                kAudioObjectSystemObject,
                &addr,
                std::mem::size_of::<i32>() as u32,
                &pid as *const i32 as *const c_void,
                &mut size,
                &mut object as *mut AudioObjectID as *mut c_void,
            )
        };
        (st == 0 && object != kAudioObjectUnknown).then_some(object)
    }

    pub(super) fn playing_apps() -> Vec<(AudioObjectID, String)> {
        let Some(own) = own_process_object() else { return Vec::new() };
        let addr = address(kAudioHardwarePropertyProcessObjectList);
        let mut size = 0;
        let system = kAudioObjectSystemObject;
        unsafe {
            if AudioObjectGetPropertyDataSize(system, &addr, 0, std::ptr::null(), &mut size) != 0 || size == 0 {
                return Vec::new();
            }
        }
        let mut ids = vec![0u32; size as usize / std::mem::size_of::<AudioObjectID>()];
        unsafe {
            if AudioObjectGetPropertyData(system, &addr, 0, std::ptr::null(), &mut size, ids.as_mut_ptr().cast()) != 0 {
                return Vec::new();
            }
        }
        ids.into_iter().filter(|&id| id != own && id != kAudioObjectUnknown &&
            get(id, kAudioProcessPropertyIsRunningOutput, 0u32) == Some(1))
            .filter_map(|id| {
                let bundle = crate::audio::macos::string_property(id, kAudioProcessPropertyBundleID)?;
                (!bundle.is_empty()).then_some((id, bundle))
            }).collect()
    }

    /// An explicit app selection must never silently widen to all system audio.
    fn create_tap(exclude_self: bool, monitor: bool, app: &str) -> Result<(AudioObjectID, String)> {
        let create = symbol("AudioHardwareCreateProcessTap");
        if create.is_null() {
            return Err(Error::Audio("este Mac no permite capturar el audio del sistema (hace falta macOS 14.2)".into()));
        }
        let create: CreateTap = unsafe { std::mem::transmute(create) };

        let specific = !app.is_empty();
        let objects: Vec<CFNumber> = if specific {
            playing_apps().into_iter().filter(|(_, bundle)| bundle == app)
                .map(|(id, _)| CFNumber::from(id as i32)).collect()
        } else if exclude_self {
            own_process_object().map(|id| CFNumber::from(id as i32)).into_iter().collect()
        } else {
            Vec::new()
        };
        if objects.is_empty() && (specific || monitor) {
            return Err(Error::Audio("audio source unavailable".into()));
        }
        if exclude_self && objects.is_empty() {
            tracing::warn!("no se encontró el proceso de Lingora en Core Audio: su voz entrará en la captura");
        }
        let processes = CFArray::from_CFTypes(&objects);
        let init = if specific { "initStereoMixdownOfProcesses:" } else { "initStereoGlobalTapButExcludeProcesses:" };

        unsafe {
            let pool = objc_autoreleasePoolPush();
            let desc = msg!(class("CATapDescription"), "alloc");
            let desc = msg!(desc, init, processes.as_concrete_TypeRef() as Id => Id);
            let result = if desc.is_null() {
                Err(Error::Audio("no se pudo describir la captura del sistema".into()))
            } else {
                msg!(desc, "setPrivate:", true => bool);
                if monitor {
                    // CATapMutedWhenTapped. Native playback resumes as soon as the tap stops reading.
                    msg!(desc, "setMuteBehavior:", 2isize => isize);
                }
                // NSUUID → NSString, toll-free bridged with CFString.
                let uuid = msg!(msg!(desc, "UUID"), "UUIDString");
                let uuid = CFString::wrap_under_get_rule(uuid as _).to_string();
                let mut tap: AudioObjectID = kAudioObjectUnknown;
                let st = create(desc, &mut tap);
                msg!(desc, "release");
                if st != 0 || tap == kAudioObjectUnknown {
                    Err(Error::Audio(format!("macOS no dejó capturar el audio del sistema (código {st})")))
                } else {
                    Ok((tap, uuid))
                }
            };
            objc_autoreleasePoolPop(pool);
            result
        }
    }

    fn destroy_tap(tap: AudioObjectID) {
        let destroy = symbol("AudioHardwareDestroyProcessTap");
        if !destroy.is_null() {
            let destroy: DestroyTap = unsafe { std::mem::transmute(destroy) };
            unsafe { destroy(tap) };
        }
    }

    /// Private aggregate whose only input is the tap.
    fn create_aggregate(tap_uuid: &str) -> Result<AudioObjectID> {
        let key = |k: &str| CFString::new(k).as_CFType();
        let text = |v: &str| CFString::new(v).as_CFType();
        let num = |v: i32| CFNumber::from(v).as_CFType();
        let tap = CFDictionary::<CFType, CFType>::from_CFType_pairs(&[(key("uid"), text(tap_uuid)), (key("drift"), num(1))]);
        let desc = CFDictionary::<CFType, CFType>::from_CFType_pairs(&[
            (key("name"), text("Lingora · audio del Mac")),
            (key("uid"), text(&format!("com.lingora.system-audio.{tap_uuid}"))),
            (key("private"), num(1)),
            (key("stacked"), num(0)),
            (key("tapautostart"), num(1)),
            (key("taps"), CFArray::from_CFTypes(&[tap.as_CFType()]).as_CFType()),
        ]);
        let mut id: AudioObjectID = 0;
        let st = unsafe { AudioHardwareCreateAggregateDevice(desc.as_concrete_TypeRef() as _, &mut id) };
        if st != 0 {
            return Err(Error::Audio(format!("no se pudo preparar la captura del sistema (código {st})")));
        }
        Ok(id)
    }

    /// What the audio thread shares with the rest: only a channel.
    struct Shared {
        stereo: bool,
        tx: mpsc::Sender<Vec<f32>>,
    }

    /// Core Audio callback: mixes down to mono and passes it to the delivery thread.
    unsafe extern "C" fn io_proc(
        _device: AudioObjectID,
        _now: *const AudioTimeStamp,
        input: *const AudioBufferList,
        _input_time: *const AudioTimeStamp,
        _output: *mut AudioBufferList,
        _output_time: *const AudioTimeStamp,
        client: *mut c_void,
    ) -> OSStatus {
        if input.is_null() || client.is_null() {
            return 0;
        }
        let shared = &*(client as *const Shared);
        let n = (*input).mNumberBuffers as usize;
        if n == 0 {
            return 0;
        }
        let buffers = std::slice::from_raw_parts((*input).mBuffers.as_ptr(), n);
        let data = |b: &AudioBuffer| {
            if b.mData.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(b.mData as *const f32, b.mDataByteSize as usize / 4)
            }
        };
        if shared.stereo {
            let first = data(&buffers[0]);
            let samples: Vec<f32> = if n == 1 {
                let channels = buffers[0].mNumberChannels.max(1) as usize;
                first.chunks_exact(channels).flat_map(|f| [f[0], *f.get(1).unwrap_or(&f[0])]).collect()
            } else {
                first.iter().zip(data(&buffers[1])).flat_map(|(&l, &r)| [l, r]).collect()
            };
            let _ = shared.tx.send(samples);
            return 0;
        }
        let mono: Vec<f32> = if n == 1 {
            // Intercalado: L R L R…
            let channels = buffers[0].mNumberChannels.max(1) as usize;
            data(&buffers[0])
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                .collect()
        } else {
            // One buffer per channel.
            let frames = buffers.iter().map(|b| data(b).len()).min().unwrap_or(0);
            (0..frames)
                .map(|i| buffers.iter().map(|b| data(b)[i]).sum::<f32>() / n as f32)
                .collect()
        };
        let _ = shared.tx.send(mono);
        0
    }

    pub struct Tap {
        tap: AudioObjectID,
        aggregate: AudioObjectID,
        proc_id: AudioDeviceIOProcID,
        shared: *mut Shared,
    }

    // The IDs are Core Audio numbers and `shared` is only freed in Drop.
    unsafe impl Send for Tap {}

    impl Tap {
        /// `on_block` gets blocks of `block` samples (1: each chunk as it arrives).
        pub fn start(
            on_block: Box<dyn Fn(Vec<f32>) + Send>,
            exclude_self: bool,
            block: usize,
            monitor: Option<std::sync::Arc<crate::audio::mix::Monitor>>,
            app: &str,
        ) -> Result<(Tap, u32)> {
            let stereo = monitor.is_some();
            let (tap, uuid) = create_tap(exclude_self, stereo, app)?;
            let aggregate = match create_aggregate(&uuid) {
                Ok(id) => id,
                Err(e) => {
                    destroy_tap(tap);
                    return Err(e);
                }
            };

            let format = get(tap, kAudioTapPropertyFormat, unsafe { std::mem::zeroed::<AudioStreamBasicDescription>() });
            let rate = get(aggregate, kAudioDevicePropertyNominalSampleRate, 0f64)
                .filter(|r| *r > 0.0)
                .or(format.map(|f| f.mSampleRate))
                .unwrap_or(48_000.0);
            if let Some(f) = format {
                tracing::info!(
                    "captura del sistema: {} Hz, {} canales, flags {:#x}",
                    f.mSampleRate,
                    f.mChannelsPerFrame,
                    f.mFormatFlags
                );
                if f.mFormatFlags & kAudioFormatFlagIsFloat == 0 {
                    unsafe { AudioHardwareDestroyAggregateDevice(aggregate) };
                    destroy_tap(tap);
                    return Err(Error::Audio("la captura del sistema no llega en float".into()));
                }
            }

            // It is grouped into fixed blocks off the audio thread.
            let (tx, rx) = mpsc::channel::<Vec<f32>>();
            std::thread::Builder::new()
                .name("lingora-system-audio".into())
                .spawn(move || {
                    if block <= 1 {
                        while let Ok(chunk) = rx.recv() {
                            on_block(chunk);
                        }
                        return;
                    }
                    let mut pending = Vec::with_capacity(block * 2);
                    let mut phase = 0;
                    while let Ok(chunk) = rx.recv() {
                        if let Some(output) = &monitor {
                            output.feed(&chunk, rate as u32, &mut phase);
                            pending.extend(chunk.chunks_exact(2).map(|s| (s[0] + s[1]) * 0.5));
                        } else {
                            pending.extend_from_slice(&chunk);
                        }
                        while pending.len() >= block {
                            on_block(pending.drain(..block).collect());
                        }
                    }
                })
                .map_err(|e| Error::Audio(format!("no se pudo arrancar la captura: {e}")))?;

            let shared = Box::into_raw(Box::new(Shared { tx, stereo }));
            let mut proc_id: AudioDeviceIOProcID = None;
            let st = unsafe { AudioDeviceCreateIOProcID(aggregate, Some(io_proc), shared as *mut c_void, &mut proc_id) };
            let mut tap = Tap { tap, aggregate, proc_id, shared };
            if st != 0 {
                tap.proc_id = None;
                return Err(Error::Audio(format!("no se pudo leer la captura del sistema (código {st})")));
            }
            let st = unsafe { AudioDeviceStart(aggregate, tap.proc_id) };
            if st != 0 {
                return Err(Error::Audio(format!("no se pudo empezar a capturar (código {st})")));
            }
            Ok((tap, rate as u32))
        }
    }

    impl Drop for Tap {
        fn drop(&mut self) {
            unsafe {
                if self.proc_id.is_some() {
                    AudioDeviceStop(self.aggregate, self.proc_id);
                    AudioDeviceDestroyIOProcID(self.aggregate, self.proc_id);
                }
                AudioHardwareDestroyAggregateDevice(self.aggregate);
                destroy_tap(self.tap);
                // Dropping the sender ends the delivery thread.
                drop(Box::from_raw(self.shared));
            }
        }
    }
}

/// Windows: WASAPI process capture (Windows 10 2004+). It excludes Lingora's
/// process tree, like the Mac tap, and fills the silent gaps with
/// zeros, because WASAPI delivers nothing when nothing is playing.
#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use windows::core::{implement, IUnknown, Interface, Ref, Result as WinResult, HRESULT};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::{
        ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
        IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
        IAudioCaptureClient, IAudioClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, WAVEFORMATEX,
    };
    use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::Win32::System::Com::{CoInitializeEx, IAgileObject, IAgileObject_Impl, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;

    /// Sample rate and channels the process capture asks for (there is no system mix).
    const RATE: u32 = 48_000;
    const CHANNELS: usize = 2;

    /// Signals that `ActivateAudioInterfaceAsync`, which is asynchronous, finished. The
    /// result is read later on the capture thread, not here: Windows calls
    /// this from another thread and it is best to do the minimum. It has to be "agile"
    /// (its documentation requires it).
    #[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
    struct Activated {
        tx: mpsc::Sender<()>,
    }

    impl IAgileObject_Impl for Activated_Impl {}

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
        fn ActivateCompleted(&self, _operation: Ref<IActivateAudioInterfaceAsyncOperation>) -> WinResult<()> {
            let _ = self.tx.send(());
            Ok(())
        }
    }

    /// Windows errors come with their own type: they are turned into text.
    fn win(e: windows::core::Error) -> Error {
        Error::Audio(format!("captura del sistema: {e}"))
    }

    /// What the activation returns. The operation and the signal are kept for as
    /// long as the capture lasts, as in Microsoft's sample, instead of dropping
    /// them right after activating.
    struct Activation {
        client: IAudioClient,
        operation: IActivateAudioInterfaceAsyncOperation,
        handler: IActivateAudioInterfaceCompletionHandler,
    }

    /// Activates the capture client of this process, with its tree excluded.
    unsafe fn activate_client() -> Result<Activation> {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: std::process::id(),
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // The parameters travel inside a PROPVARIANT of blob type.
        let blob = windows::Win32::System::Com::BLOB {
            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: &mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS as *mut u8,
        };
        // `ManuallyDrop`: windows-rs's PROPVARIANT calls `PropVariantClear` when
        // dropped, which frees the blob with `CoTaskMemFree`. Here the blob points to
        // `params`, on the stack: freeing it corrupts memory (0xc0000374). The
        // `wasapi` crate does the same.
        let prop = std::mem::ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 { blob },
                    ..Default::default()
                }),
            },
        });

        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Activated { tx }.into();
        tracing::info!("captura del sistema: pidiendo la captura a Windows");
        // The operation is kept until the result is read: dropping it earlier is not safe.
        let operation = ActivateAudioInterfaceAsync(
            windows::core::w!("VAD\\Process_Loopback"),
            &IAudioClient::IID,
            Some(&*prop as *const PROPVARIANT),
            &handler,
        )
        .map_err(win)?;
        tracing::info!("captura del sistema: esperando la respuesta de Windows");
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| Error::Audio("Windows no respondió al pedir el audio del sistema".into()))?;
        tracing::info!("captura del sistema: Windows respondió");
        let mut status = HRESULT(0);
        let mut unknown: Option<IUnknown> = None;
        operation.GetActivateResult(&mut status, &mut unknown).map_err(win)?;
        tracing::info!("captura del sistema: resultado {status:?}");
        status.ok().map_err(win)?;
        let unknown = unknown.ok_or_else(|| Error::Audio("Windows no dejó capturar el audio del sistema".into()))?;
        let client = unknown.cast::<IAudioClient>().map_err(win)?;
        tracing::info!("captura del sistema: cliente listo");
        drop(unknown);
        tracing::info!("captura del sistema: respuesta soltada");
        Ok(Activation { client, operation, handler })
    }

    /// Windows's signal when audio arrives; it closes when dropped.
    struct Event(HANDLE);

    impl Drop for Event {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// What is needed to read the capture; it is freed when dropped. The order of
    /// the fields matters: the signal closes after the client is dropped, and
    /// the activation is dropped last.
    struct Session {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        event: Event,
        _operation: IActivateAudioInterfaceAsyncOperation,
        _handler: IActivateAudioInterfaceCompletionHandler,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }

    unsafe fn open() -> Result<Session> {
        // Each capture thread needs COM; if it was already started, it does not matter.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Each step leaves a line in the log: if the app crashes, it says how far it got.
        tracing::info!("captura del sistema: activando");
        let Activation { client, operation, handler } = activate_client()?;
        tracing::info!("captura del sistema: activada");
        // GetMixFormat does not work in process capture: the format has to be requested.
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * CHANNELS as u32 * 4,
            nBlockAlign: (CHANNELS * 4) as u16,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let event = Event(CreateEventW(None, false, false, None).map_err(win)?);
        tracing::info!("captura del sistema: aviso creado");
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        // A 20 ms buffer (in 100 ns units), like Microsoft's sample: this
        // capture has no period of its own and with 0 Windows cannot compute one.
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &format, None).map_err(win)?;
        tracing::info!("captura del sistema: formato aceptado");
        client.SetEventHandle(event.0).map_err(win)?;
        let capture: IAudioCaptureClient = client.GetService().map_err(win)?;
        client.Start().map_err(win)?;
        tracing::info!("captura del sistema: en marcha");
        Ok(Session { client, capture, event, _operation: operation, _handler: handler })
    }

    /// Reads what arrives and delivers mono blocks until `stop` is set.
    unsafe fn pump(session: &Session, on_block: &dyn Fn(Vec<f32>), stop: &AtomicBool) {
        let started = Instant::now();
        let mut delivered: u64 = 0;
        let mut pending: Vec<f32> = Vec::with_capacity(BLOCK_FRAMES * 2);
        let mut first = true;
        while !stop.load(Ordering::Relaxed) {
            WaitForSingleObject(session.event.0, 20);
            while let Ok(packet) = session.capture.GetNextPacketSize() {
                if packet == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                if session.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                    break;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    pending.extend(std::iter::repeat(0.0).take(frames as usize));
                } else {
                    let samples = std::slice::from_raw_parts(data as *const f32, frames as usize * CHANNELS);
                    pending.extend(samples.chunks_exact(CHANNELS).map(|f| (f[0] + f[1]) / 2.0));
                }
                if first {
                    tracing::info!("captura del sistema: primer paquete ({frames} muestras, flags {flags})");
                    first = false;
                }
                delivered += frames as u64;
                let _ = session.capture.ReleaseBuffer(frames);
            }
            // If the clock runs ahead of what was received, that stretch was silence.
            let expected = (started.elapsed().as_secs_f64() * RATE as f64) as u64;
            if expected > delivered {
                pending.extend(std::iter::repeat(0.0).take((expected - delivered) as usize));
                delivered = expected;
            }
            while pending.len() >= BLOCK_FRAMES {
                on_block(pending.drain(..BLOCK_FRAMES).collect());
            }
        }
    }

    /// If the Windows version does not support the capture, `start` says so with an error.
    pub fn supported() -> bool {
        true
    }

    pub struct Tap {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Tap {
        pub fn start(on_block: Box<dyn Fn(Vec<f32>) + Send>) -> Result<(Tap, u32)> {
            let stop = Arc::new(AtomicBool::new(false));
            let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
            let thread_stop = stop.clone();
            let thread = std::thread::Builder::new()
                .name("lingora-system-audio".into())
                .spawn(move || unsafe {
                    match open() {
                        Ok(session) => {
                            let _ = ready_tx.send(Ok(()));
                            pump(&session, &*on_block, &thread_stop);
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                        }
                    }
                })
                .map_err(|e| Error::Audio(format!("no se pudo arrancar la captura: {e}")))?;
            ready_rx
                .recv()
                .map_err(|_| Error::Audio("la captura del sistema no arrancó".into()))??;
            Ok((Tap { stop, thread: Some(thread) }, RATE))
        }
    }

    impl Drop for Tap {
        fn drop(&mut self) {
            tracing::info!("captura del sistema: deteniendo");
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            tracing::info!("captura del sistema: detenida");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captures while `say` speaks and checks that sound arrives. It needs the
    /// system audio recording permission.
    #[test]
    #[ignore]
    fn captures_system_audio() {
        assert!(supported());
        let peak = std::sync::Arc::new(std::sync::Mutex::new(0f32));
        let blocks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (p, b) = (peak.clone(), blocks.clone());
        let capture = start(move |block| {
            let max = block.iter().fold(0f32, |m, v| m.max(v.abs()));
            let mut p = p.lock().unwrap();
            *p = p.max(max);
            b.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        })
        .unwrap();
        std::process::Command::new("say").arg("Testing the system audio capture").status().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let rate = capture.sample_rate;
        drop(capture);
        let peak = *peak.lock().unwrap();
        let blocks = blocks.load(std::sync::atomic::Ordering::Relaxed);
        eprintln!("{rate} Hz, {blocks} bloques, pico {peak}");
        assert!(blocks > 0, "no llegaron bloques");
        assert!(peak > 0.01, "solo llegó silencio (¿falta el permiso?)");
    }
}
