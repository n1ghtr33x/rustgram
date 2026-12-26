//! Listens to what the computer plays: one program, or all but one. Windows
//! mixes it before it reaches a device, so the others in a call can be left out
//! and never hear themselves.

use crate::{
    calls::call_sound::{PIECE, Running, keep},
    media::record::{Microphone, format},
};
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::{
    mem::ManuallyDrop,
    sync::mpsc::{Sender, channel},
    time::Duration,
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::{
            Com::{BLOB, StructuredStorage::*},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, IUnknown, Interface, Ref, implement},
};

/// Whose sound it is, by the number of a process. Its children belong to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    Only(u32),
    AllBut(u32),
}

impl Whose {
    pub fn read(value: &Value) -> Option<Self> {
        let id = |name: &str| value[name].as_u64().map(|id| id as u32);
        id("only").map(Self::Only).or_else(|| id("all_but").map(Self::AllBut))
    }

    pub fn message(self) -> Value {
        match self {
            Self::Only(id) => json!({ "only": id }),
            Self::AllBut(id) => json!({ "all_but": id }),
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn open(whose: Whose) -> Result<Microphone> {
    crate::media::video::start_media_foundation()?;
    let (id, mode) = match whose {
        Whose::Only(id) => (id, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        Whose::AllBut(id) => (id, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
    };
    let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: id,
                ProcessLoopbackMode: mode,
            },
        },
    };
    let blob = BLOB {
        cbSize: size_of_val(&wanted) as u32,
        pBlobData: (&raw mut wanted).cast(),
    };
    // Windows must not free what it points to.
    let wrapped = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { blob },
            }),
        },
    });
    let (sender, done) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(sender).into();
    // SAFETY: `wanted` and `wrapped` outlive the call that reads them; the result
    // is only taken after Windows has said that it is there.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*wrapped),
            &handler,
        )?;
        done.recv_timeout(Duration::from_secs(5)).context("Windows does not answer")?;
        let (mut result, mut client) = (HRESULT(0), None::<IUnknown>);
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        let client: IAudioClient = client.context("no client")?.cast()?;
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                5_000_000,
                0,
                &format(),
                None,
            )
            .context("the computer cannot be listened to")?;
        Ok(Microphone::from_client(client)?)
    }
}

/// Passes on pieces of 10 ms. While nothing plays there may be none.
pub fn listen(
    whose: Whose,
    mut heard: impl FnMut(&[i16]) + Send + 'static,
    trouble: impl FnOnce() + Send + 'static,
) -> Running {
    keep(trouble, move |stop| {
        let mut rest = Vec::new();
        open(whose)?.listen(stop, |samples| {
            rest.extend_from_slice(samples);
            let whole = rest.len() / PIECE * PIECE;
            rest[..whole].chunks_exact(PIECE).for_each(&mut heard);
            rest.drain(..whole);
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calls::call_sound::{Voice, play}, media::record::RATE};
    use std::sync::{Arc, Mutex};

    #[test]
    fn it_is_told_whose_sound() {
        for whose in [Whose::Only(7), Whose::AllBut(9)] {
            assert_eq!(Whose::read(&whose.message()), Some(whose));
        }
        assert_eq!(Whose::read(&Value::Null), None);
    }

    /// How much of a sound is one tone, from 0 to 1
    fn share(samples: &[i16], pitch: f32) -> f32 {
        let (mut re, mut im, mut all) = (0f64, 0f64, 1f64);
        for (i, sample) in samples.iter().enumerate() {
            let turn = (i as f32 * pitch / RATE as f32).fract() as f64 * std::f64::consts::TAU;
            let sample = *sample as f64;
            re += sample * turn.cos();
            im += sample * turn.sin();
            all += sample * sample;
        }
        (2. * (re * re + im * im) / (samples.len().max(1) as f64 * all)) as f32
    }

    /// Plays to speakers that do not exist (`RUSTGRAM_SPEAKER` is their id), so
    /// nothing is heard. Nothing that is listened to is kept.
    #[test]
    #[ignore = "needs a speaker that nobody hears"]
    fn own_sound_is_heard_or_left_out() {
        let speaker = std::env::var("RUSTGRAM_SPEAKER").unwrap();
        let voice = Voice::default();
        let _playing = play(&voice, Some(speaker), || panic!("no speaker"));
        let own = std::process::id();
        let gathered = [Whose::Only(own), Whose::AllBut(own)].map(|whose| {
            let sound = Arc::new(Mutex::new(Vec::new()));
            let kept = sound.clone();
            let running = listen(whose, move |s| kept.lock().unwrap().extend_from_slice(s), || {
                panic!("no sound of the computer")
            });
            (sound, running)
        });
        let mut at = 0;
        for _ in 0..300 {
            let piece: Vec<i16> = (at..at + PIECE)
                .map(|i| ((i as f32 * 1234. * std::f32::consts::TAU / RATE as f32).sin() * 9000.) as i16)
                .collect();
            at = (at + PIECE) % RATE as usize;
            voice.put(1, &piece);
            std::thread::sleep(Duration::from_millis(10));
        }
        let [with, without] = gathered.map(|(sound, _)| {
            let sound = sound.lock().unwrap();
            let end = &sound[sound.len().saturating_sub(RATE as usize)..];
            println!("{} samples, {:.3} of it the tone", sound.len(), share(end, 1234.));
            share(end, 1234.)
        });
        assert!(with > 0.9, "{with}");
        assert!(without < 0.05, "{without}");
    }
}
