//! Each lane owns its retry budget, heartbeat and speech watchdog.
use super::{Duration, Instant, Result};
use serde_json::Value;

pub const DELAYS: [u64; 6] = [1, 2, 4, 8, 15, 30];

#[derive(Default)]
pub struct Recovery {
    pub attempts: usize,
    // A loud room or music can resemble speech. Allow only one speculative
    // restart until Gemini actually translates something.
    probed: bool,
}

impl Recovery {
    pub fn retry(&mut self, reason: &'static str) -> Result<Duration> {
        if !matches!(reason, "offline" | "disconnected" | "stalled") {
            return Err(reason);
        }
        let delay = DELAYS.get(self.attempts).ok_or(reason)?;
        self.attempts += 1;
        self.probed |= reason == "stalled";
        Ok(Duration::from_secs(*delay))
    }
}

const QUIET: Duration = Duration::from_secs(12);
const PONG: Duration = Duration::from_secs(8);
const WINDOW: Duration = Duration::from_secs(20);

pub struct Health {
    pub deadline: Instant,
    ping_sent: bool,
    started: Instant,
    window: Instant,
    voiced: f32,
    untranslated: usize,
    target: &'static str,
}

impl Health {
    pub fn new(now: Instant, target: &'static str) -> Self {
        Self {
            deadline: now + QUIET,
            ping_sent: false,
            started: now,
            window: now,
            voiced: 0.,
            untranslated: 0,
            target,
        }
    }

    // WebSocket control frames keep the transport check independent of voice.
    pub fn ping(&mut self, now: Instant) -> Result<()> {
        if self.ping_sent {
            return Err("offline");
        }
        self.ping_sent = true;
        self.deadline = now + PONG;
        Ok(())
    }

    pub fn received(&mut self, now: Instant, msg: &Value, recovery: &mut Recovery) {
        self.deadline = now + QUIET;
        self.ping_sent = false;
        if now.duration_since(self.started) >= Duration::from_secs(30) {
            recovery.attempts = 0;
        }
        let c = &msg["serverContent"];
        let input = &c["inputTranscription"];
        let output = c["outputTranscription"]["text"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
            || c["modelTurn"]["parts"]
                .as_array()
                .is_some_and(|parts| parts.iter().any(|p| p.get("inlineData").is_some()));
        if output || c["interrupted"] == true {
            self.reset(now);
            if output {
                recovery.probed = false;
            }
        } else if let Some(text) = input["text"].as_str().filter(|s| !s.trim().is_empty()) {
            // echoTargetLanguage=false: speech already in the target language
            // may legitimately produce a transcript but no translated audio.
            let language = input["languageCode"].as_str().unwrap_or("");
            if language.is_empty() || language.split('-').next() == self.target.split('-').next() {
                self.reset(now);
            } else {
                self.untranslated += text.chars().count();
            }
        }
    }

    fn reset(&mut self, now: Instant) {
        self.window = now;
        self.voiced = 0.;
        self.untranslated = 0;
    }

    pub fn input(&mut self, now: Instant, level: f32, seconds: f32, recovery: &Recovery) -> Result<()> {
        if level > 0.008 {
            self.voiced += seconds;
        }
        if now.duration_since(self.window) >= WINDOW {
            let stalled = self.voiced >= 6. || self.untranslated >= 40;
            self.reset(now);
            if stalled && !recovery.probed {
                return Err("stalled");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_transient_errors_consume_the_bounded_lane_budget() {
        let mut policy = Recovery::default();
        for error in [
            "quota", "missing", "invalid", "access", "protocol", "input", "output", "virtual", "closed",
        ] {
            assert_eq!(policy.retry(error), Err(error));
        }
        for delay in DELAYS {
            assert_eq!(policy.retry("offline"), Ok(Duration::from_secs(delay)));
        }
        assert_eq!(policy.retry("disconnected"), Err("disconnected"));
        let now = Instant::now();
        let mut health = Health::new(now, "es");
        health.received(now, &Value::Null, &mut policy);
        assert_eq!(policy.retry("offline"), Err("offline"));
        health.received(now + Duration::from_secs(31), &Value::Null, &mut policy);
        assert_eq!(policy.retry("disconnected"), Ok(Duration::from_secs(1)));
    }

    #[test]
    fn silence_can_continue_but_a_half_open_socket_times_out() {
        let now = Instant::now();
        let mut health = Health::new(now, "es");
        let mut policy = Recovery::default();
        for i in 1..=30 {
            let t = now + QUIET * i;
            assert_eq!(health.deadline, t);
            health.input(t, 0., 12., &policy).unwrap();
            health.ping(t).unwrap();
            health.received(t, &Value::Null, &mut policy);
        }
        health.ping(health.deadline).unwrap();
        assert_eq!(health.ping(health.deadline), Err("offline"));
    }

    #[test]
    fn loud_input_without_output_triggers_once_until_translation_returns() {
        let now = Instant::now();
        let mut health = Health::new(now, "es");
        let mut policy = Recovery::default();
        assert_eq!(health.input(now + WINDOW, 0.1, 7., &policy), Err("stalled"));
        policy.retry("stalled").unwrap();
        health.input(now + WINDOW * 2, 0.1, 7., &policy).unwrap();
        health.received(
            now + WINDOW * 2,
            &json!({"serverContent":{"outputTranscription":{"text":"Hola"}}}),
            &mut policy,
        );
        assert_eq!(health.input(now + WINDOW * 3, 0.1, 7., &policy), Err("stalled"));
    }

    #[test]
    fn detect_source_transcript_without_translation_even_at_low_volume() {
        let now = Instant::now();
        let mut health = Health::new(now, "es");
        let mut policy = Recovery::default();
        health.received(
            now,
            &json!({"serverContent":{"inputTranscription":{
                "languageCode":"en-US","text":"The train to London will be arriving in five minutes."
            }}}),
            &mut policy,
        );
        assert_eq!(health.input(now + WINDOW, 0.001, 1., &policy), Err("stalled"));
    }

    #[test]
    fn target_language_speech_is_not_a_stall() {
        let now = Instant::now();
        let mut health = Health::new(now, "pt-BR");
        let mut policy = Recovery::default();
        for i in 1..90 {
            let t = now + Duration::from_secs(i);
            health.input(t, 0.1, 1., &policy).unwrap();
            health.received(
                t,
                &json!({"serverContent":{"inputTranscription":{"languageCode":"pt-PT","text":"Olá"}}}),
                &mut policy,
            );
        }
    }
}
