//! Count PCM at the transport boundary, independently of playback, retries and drafts.
//! Only sample counts cross IPC. Flush residual usage before the lane's end event.
use super::{Channel, Duration, Instant, Mutex, Value};
use serde_json::json;

struct Batch {
    input: u64,
    output: u64,
    last: Instant,
}

pub(super) struct Usage<'a> {
    pub events: &'a Channel<Value>,
    batch: Mutex<Batch>,
}

impl<'a> Usage<'a> {
    pub fn new(events: &'a Channel<Value>) -> Self {
        Self {
            events,
            batch: Mutex::new(Batch {
                input: 0,
                output: 0,
                last: Instant::now(),
            }),
        }
    }

    pub fn sent(&self, bytes: usize) {
        self.add((bytes / 2) as u64, 0);
    }

    pub fn received(&self, msg: &Value) {
        let Some(parts) = msg["serverContent"]["modelTurn"]["parts"].as_array() else {
            return;
        };
        // Standard base64 encodes three bytes per four characters, less padding.
        // Measure once on receipt, even if the user disabled or muted audio.
        let mut samples = 0;
        for part in parts {
            let audio = &part["inlineData"];
            if audio["mimeType"].as_str().is_some_and(|s| !s.starts_with("audio/pcm")) {
                continue;
            }
            if let Some(data) = audio["data"].as_str() {
                let bytes = data.trim_end_matches('=').len() * 3 / 4;
                samples += (bytes / 2) as u64;
            }
        }
        self.add(0, samples);
    }

    fn add(&self, input: u64, output: u64) {
        let mut batch = self.batch.lock().unwrap();
        batch.input += input;
        batch.output += output;
        if batch.last.elapsed() >= Duration::from_secs(1) {
            self.flush(&mut batch);
        }
    }

    fn flush(&self, batch: &mut Batch) {
        if batch.input == 0 && batch.output == 0 {
            return;
        }
        let _ = self
            .events
            .send(json!({"type":"usage","input":batch.input,"output":batch.output}));
        batch.input = 0;
        batch.output = 0;
        batch.last = Instant::now();
    }
}

impl Drop for Usage<'_> {
    fn drop(&mut self) {
        self.flush(&mut self.batch.lock().unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn counts_pcm_once_across_batches_and_flushes_the_tail() {
        let (tx, rx) = std::sync::mpsc::channel();
        let events = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(s) = body {
                tx.send(serde_json::from_str::<Value>(&s).unwrap()).unwrap();
            }
            Ok(())
        });
        let usage = Usage::new(&events);
        usage.received(&json!({"serverContent":{"inputTranscription":{"text":"hi"}}}));
        usage.sent(32000);
        usage.batch.lock().unwrap().last -= Duration::from_secs(2);
        usage.received(&json!({"serverContent":{"modelTurn":{"parts":[
            {"inlineData":{"data":STANDARD.encode([0;47998]),"mimeType":"audio/pcm;rate=24000"}},
            {"inlineData":{"data":"AA==","mimeType":"application/octet-stream"}},
            {"inlineData":{"data":"AAA="}}
        ]}}}));
        usage.sent(64);
        drop(usage);
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"type":"usage","input":16000,"output":24000})
        );
        assert_eq!(rx.try_recv().unwrap(), json!({"type":"usage","input":32,"output":0}));
        assert!(rx.try_recv().is_err());
    }
}
