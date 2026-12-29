// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Phrases heard through the microphone, by Windows itself (`Windows.Media.SpeechRecognition`):
//! from a list, so on this computer and without the network. The microphone is open from
//! [`listen`] until its [`Listening`] is dropped, or nothing was said for a while.

use std::sync::Arc;
use std::time::Duration;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs,
    SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechRecognitionConfidence,
    SpeechRecognitionListConstraint, SpeechRecognitionResultStatus, SpeechRecognizer,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{HRESULT, HSTRING, Ref};
use windows_collections::IIterable;

use crate::types::{Heard, HeardSink, Listening, SpeechEnd};

/// Without a word for this long, the microphone is let go.
const QUIET: Duration = Duration::from_secs(120);

/// No access to the microphone, by the privacy settings.
const ACCESS_DENIED: HRESULT = HRESULT(0x8007_0005_u32.cast_signed());
/// The user never accepted Windows' speech policy.
const POLICY: HRESULT = HRESULT(0x8004_5509_u32.cast_signed());
/// `MF_E_NO_CAPTURE_DEVICES_AVAILABLE`.
const NO_DEVICE: HRESULT = HRESULT(0xC00D_ABE0_u32.cast_signed());

/// The languages Windows can hear phrases in ("es-MX"). Background thread.
pub fn languages() -> Vec<String> {
    in_com(|| {
        let found = SpeechRecognizer::SupportedGrammarLanguages()?;
        found
            .into_iter()
            .map(|language| Ok(language.LanguageTag()?.to_string_lossy()))
            .collect::<windows::core::Result<Vec<String>>>()
    })
    .unwrap_or_default()
}

/// Opens the microphone and tells `heard` which of `phrases` is said, in `language`. Returns at
/// once: the work is a thread's of its own.
pub fn listen(language: String, phrases: Vec<String>, heard: HeardSink) -> Listening {
    let (listening, asks) = Listening::new();
    let sink = Arc::clone(&heard);
    let spawned = std::thread::Builder::new()
        .name("speech".into())
        .spawn(move || {
            let ended = in_com(|| hear(&language, phrases, &asks, &heard));
            let why = match ended {
                Ok(None) => return,
                Ok(Some(why)) => why,
                Err(e) if matches!(e.code(), ACCESS_DENIED | POLICY) => SpeechEnd::Denied,
                Err(e) if e.code() == NO_DEVICE => SpeechEnd::NoMicrophone,
                Err(e) => SpeechEnd::Failed(e.message()),
            };
            heard(Heard::Ended(why));
        });
    if let Err(e) = spawned {
        sink(Heard::Ended(SpeechEnd::Failed(e.to_string())));
    }
    listening
}

/// What wakes the thread that listens.
enum Wake {
    /// Other phrases, or none: nobody listens any more.
    Phrases(Option<Vec<String>>),
    Ended(SpeechRecognitionResultStatus),
}

/// `None`: it was told to stop.
fn hear(
    language: &str,
    phrases: Vec<String>,
    asks: &flume::Receiver<Vec<String>>,
    heard: &HeardSink,
) -> windows::core::Result<Option<SpeechEnd>> {
    let language = Language::CreateLanguage(&HSTRING::from(language))?;
    let recognizer = SpeechRecognizer::Create(&language)?;
    let session = recognizer.ContinuousRecognitionSession()?;
    session.SetAutoStopSilenceTimeout(TimeSpan::from(QUIET))?;
    let sink = Arc::clone(heard);
    session.ResultGenerated(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechContinuousRecognitionResultGeneratedEventArgs>| {
            let result = args.ok()?.Result()?;
            let confidence = result.Confidence()?;
            let text = result.Text()?.to_string_lossy();
            if confidence != SpeechRecognitionConfidence::Rejected && !text.is_empty() {
                let sure = confidence != SpeechRecognitionConfidence::Low;
                sink(Heard::Said { text, sure });
            }
            Ok(())
        },
    ))?;
    let (ended, ends) = flume::unbounded();
    session.Completed(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechContinuousRecognitionCompletedEventArgs>| {
            let _ = ended.send(args.ok()?.Status()?);
            Ok(())
        },
    ))?;
    let mut phrases = Some(phrases);
    loop {
        if let Some(phrases) = phrases.take() {
            compile(&recognizer, &phrases)?;
            // What ended before is of the phrases before.
            drop(ends.drain());
            session.StartAsync()?.join()?;
            heard(Heard::Ready);
        }
        let wake = flume::Selector::new()
            .recv(asks, |asked| Wake::Phrases(asked.ok()))
            .recv(&ends, |status| {
                Wake::Ended(status.unwrap_or(SpeechRecognitionResultStatus::Unknown))
            })
            .wait();
        match wake {
            Wake::Phrases(asked) => {
                // Refused when it ended by itself in the meantime.
                let _ = session.CancelAsync().and_then(|stopping| stopping.join());
                match asked {
                    Some(asked) => phrases = Some(asks.drain().last().unwrap_or(asked)),
                    None => return Ok(None),
                }
            }
            Wake::Ended(status) => {
                return Ok(Some(match status {
                    SpeechRecognitionResultStatus::MicrophoneUnavailable => SpeechEnd::NoMicrophone,
                    SpeechRecognitionResultStatus::Success
                    | SpeechRecognitionResultStatus::TimeoutExceeded
                    | SpeechRecognitionResultStatus::PauseLimitExceeded
                    | SpeechRecognitionResultStatus::UserCanceled => SpeechEnd::Quiet,
                    other => SpeechEnd::Failed(format!("status {}", other.0)),
                }));
            }
        }
    }
}

fn compile(recognizer: &SpeechRecognizer, phrases: &[String]) -> windows::core::Result<()> {
    let phrases: Vec<HSTRING> = phrases.iter().map(HSTRING::from).collect();
    let list = SpeechRecognitionListConstraint::Create(&IIterable::from(phrases))?;
    let constraints = recognizer.Constraints()?;
    constraints.Clear()?;
    constraints.Append(&list)?;
    let status = recognizer.CompileConstraintsAsync()?.join()?.Status()?;
    if status == SpeechRecognitionResultStatus::Success {
        Ok(())
    } else {
        Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            format!("the phrases were refused: {}", status.0),
        ))
    }
}

fn in_com<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: this background thread's own COM init; CoUninitialize only on success.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let result = work();
    if com.is_ok() {
        // SAFETY: pairs with the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows takes a list as long as ours can be. The microphone stays closed: nothing is
    /// started. Without a recognizer on this computer there is nothing to try.
    #[test]
    fn windows_takes_the_phrases() {
        let Some(tag) = languages().into_iter().next() else {
            return;
        };
        in_com(|| {
            let language = Language::CreateLanguage(&HSTRING::from(tag)).unwrap();
            let recognizer = SpeechRecognizer::Create(&language).unwrap();
            let phrases: Vec<String> = (0..400).map(|n| format!("abrir carpeta {n}")).collect();
            compile(&recognizer, &phrases).unwrap();
            // And others after them.
            compile(&recognizer, &["volver".to_owned(), "fotos 2026".to_owned()]).unwrap();
        });
    }
}
