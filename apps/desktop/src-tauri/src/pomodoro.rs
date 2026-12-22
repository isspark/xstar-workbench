//! Pomodoro timer runtime and persistence helpers.
//!
//! The timer is authoritative in Rust: the panel window can be closed, the
//! desktop can be hidden and the WebView timers can be throttled. Every value
//! shown in the UI is derived from the stored deadline, never from a frontend
//! interval.

use crate::notify::{self, NotificationItem};
use crate::store::{Host, R};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

pub const LIMIT: usize = 64 * 1024;
const VERSION: u8 = 1;
const MIN_MINUTES: u32 = 1;
const MAX_MINUTES: u32 = 180;
const MIN_EVERY: u32 = 2;
const MAX_EVERY: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Work,
    ShortBreak,
    LongBreak,
}

impl Phase {
    fn idle_total(self, settings: &Settings) -> u64 {
        let minutes = match self {
            Self::Work => settings.work_min,
            Self::ShortBreak => settings.short_min,
            Self::LongBreak => settings.long_min,
        };
        u64::from(minutes) * 60_000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Running,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub work_min: u32,
    pub short_min: u32,
    pub long_min: u32,
    pub long_every: u32,
    pub auto_start_break: bool,
    pub auto_start_work: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            work_min: 25,
            short_min: 5,
            long_min: 15,
            long_every: 4,
            auto_start_break: false,
            auto_start_work: false,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> R<()> {
        for (label, value) in [
            ("专注时长", self.work_min),
            ("短休息时长", self.short_min),
            ("长休息时长", self.long_min),
        ] {
            if !(MIN_MINUTES..=MAX_MINUTES).contains(&value) {
                return Err(format!("{label}需在 {MIN_MINUTES} 到 {MAX_MINUTES} 分钟之间"));
            }
        }
        if !(MIN_EVERY..=MAX_EVERY).contains(&self.long_every) {
            return Err(format!("长休息间隔需在 {MIN_EVERY} 到 {MAX_EVERY} 轮之间"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Runtime {
    pub settings: Settings,
    pub phase: Phase,
    pub status: Status,
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub deadline_ms: Option<u64>,
    pub cycle_done: u32,
    pub completed: u32,
}

impl Default for Runtime {
    fn default() -> Self {
        let settings = Settings::default();
        let total_ms = Phase::Work.idle_total(&settings);
        Self {
            settings,
            phase: Phase::Work,
            status: Status::Idle,
            remaining_ms: total_ms,
            total_ms,
            deadline_ms: None,
            cycle_done: 0,
            completed: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub phase: Phase,
    pub status: Status,
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub cycle_done: u32,
    pub completed: u32,
    pub settings: Settings,
    pub now_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub finished: Phase,
    pub next: Phase,
    pub auto_started: bool,
    pub title: String,
    pub body: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedRuntime {
    phase: Phase,
    status: Status,
    remaining_ms: u64,
    total_ms: u64,
    deadline_ms: Option<u64>,
    cycle_done: u32,
    completed: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedState {
    version: u8,
    settings: Settings,
    runtime: SavedRuntime,
}

fn now_ms() -> u64 {
    notify::now_ms()
}

impl Runtime {
    pub fn remaining_at(&self, now: u64) -> u64 {
        if self.status == Status::Running {
            self.deadline_ms.map_or(0, |deadline| deadline.saturating_sub(now))
        } else {
            self.remaining_ms
        }
    }

    pub fn snapshot(&self, now: u64) -> Snapshot {
        Snapshot {
            phase: self.phase,
            status: self.status,
            remaining_ms: self.remaining_at(now),
            total_ms: self.total_ms,
            cycle_done: self.cycle_done,
            completed: self.completed,
            settings: self.settings.clone(),
            now_ms: now,
        }
    }

    pub fn start(&mut self, now: u64) -> R<()> {
        match self.status {
            Status::Running => return Err("计时器正在运行".into()),
            Status::Paused => return Err("请继续当前计时".into()),
            Status::Idle => {}
        }
        if self.remaining_ms == 0 {
            self.remaining_ms = self.total_ms;
        }
        self.status = Status::Running;
        self.deadline_ms = Some(now.saturating_add(self.remaining_ms));
        Ok(())
    }

    pub fn pause(&mut self, now: u64) -> R<()> {
        if self.status != Status::Running {
            return Err("计时器当前没有运行".into());
        }
        self.remaining_ms = self.remaining_at(now);
        self.deadline_ms = None;
        self.status = Status::Paused;
        Ok(())
    }

    pub fn resume(&mut self, now: u64) -> R<()> {
        if self.status != Status::Paused {
            return Err("计时器当前没有暂停".into());
        }
        if self.remaining_ms == 0 {
            self.remaining_ms = self.total_ms;
        }
        self.status = Status::Running;
        self.deadline_ms = Some(now.saturating_add(self.remaining_ms));
        Ok(())
    }

    pub fn reset(&mut self) -> R<()> {
        self.status = Status::Idle;
        self.deadline_ms = None;
        self.total_ms = self.phase.idle_total(&self.settings);
        self.remaining_ms = self.total_ms;
        Ok(())
    }

    pub fn skip(&mut self, now: u64) -> R<()> {
        let keep_flow = self.status == Status::Running;
        let next = match self.phase {
            Phase::Work => Phase::ShortBreak,
            Phase::ShortBreak => Phase::Work,
            Phase::LongBreak => {
                self.cycle_done = 0;
                Phase::Work
            }
        };
        self.enter(next, false, keep_flow, now);
        Ok(())
    }

    pub fn set_settings(&mut self, next: Settings, now: u64) -> R<()> {
        next.validate()?;
        self.settings = next;
        // A running or paused phase keeps the duration captured when it began.
        // An idle phase has not started yet, so it immediately reflects edits.
        if self.status == Status::Idle {
            self.total_ms = self.phase.idle_total(&self.settings);
            self.remaining_ms = self.total_ms;
            self.deadline_ms = None;
        } else if self.status == Status::Running {
            // Keep the deadline untouched: remaining time derives from it.
            let _ = now;
        }
        Ok(())
    }

    fn enter(&mut self, phase: Phase, auto_start: bool, keep_running: bool, now: u64) {
        self.phase = phase;
        self.status = Status::Idle;
        self.deadline_ms = None;
        self.total_ms = phase.idle_total(&self.settings);
        self.remaining_ms = self.total_ms;
        if auto_start || keep_running {
            self.status = Status::Running;
            self.deadline_ms = Some(now.saturating_add(self.total_ms));
        }
    }

    fn complete(&mut self, now: u64) -> Completion {
        let finished = self.phase;
        let (next, auto_started, title, body) = match finished {
            Phase::Work => {
                self.completed = self.completed.saturating_add(1);
                self.cycle_done = self
                    .cycle_done
                    .saturating_add(1)
                    .min(self.settings.long_every);
                let long = self.cycle_done >= self.settings.long_every;
                let next = if long { Phase::LongBreak } else { Phase::ShortBreak };
                let body = if long {
                    "做得不错，进入长休息"
                } else {
                    "休息一下，进入短休息"
                };
                (next, self.settings.auto_start_break, "专注完成", body)
            }
            Phase::ShortBreak => (
                Phase::Work,
                self.settings.auto_start_work,
                "短休息结束",
                "准备开始下一轮专注",
            ),
            Phase::LongBreak => {
                self.cycle_done = 0;
                (
                    Phase::Work,
                    self.settings.auto_start_work,
                    "长休息结束",
                    "新的一轮开始了",
                )
            }
        };
        self.enter(next, auto_started, false, now);
        Completion {
            finished,
            next,
            auto_started,
            title: title.into(),
            body: if auto_started {
                format!("{body}，下一阶段已自动开始")
            } else {
                format!("{body}，点击开始进入下一阶段")
            },
        }
    }

    /// Advances a running timer to `now`. At most one phase is settled per
    /// call, so a long sleep or a closed app cannot cascade through cycles.
    pub fn tick(&mut self, now: u64) -> Option<Completion> {
        if self.status != Status::Running {
            return None;
        }
        let deadline = self.deadline_ms?;
        if now < deadline {
            return None;
        }
        Some(self.complete(now))
    }

    pub fn from_json(text: &str, now: u64) -> R<Self> {
        let saved: SavedState =
            serde_json::from_str(text).map_err(|_| "番茄时钟数据损坏".to_string())?;
        if saved.version != VERSION {
            return Err("番茄时钟数据版本不兼容".into());
        }
        saved.settings.validate()?;
        let rt = saved.runtime;
        let max_total = u64::from(MAX_MINUTES) * 60_000;
        if rt.total_ms == 0 || rt.total_ms > max_total {
            return Err("番茄时钟阶段时长无效".into());
        }
        if rt.remaining_ms > rt.total_ms {
            return Err("番茄时钟剩余时间无效".into());
        }
        if rt.cycle_done > MAX_EVERY || rt.completed > 1_000_000 {
            return Err("番茄时钟轮次无效".into());
        }
        let mut runtime = Self {
            settings: saved.settings,
            phase: rt.phase,
            status: rt.status,
            remaining_ms: rt.remaining_ms,
            total_ms: rt.total_ms,
            deadline_ms: None,
            cycle_done: rt.cycle_done,
            completed: rt.completed,
        };
        match runtime.status {
            Status::Running => {
                let deadline = rt.deadline_ms.ok_or_else(|| "番茄时钟运行状态无效".to_string())?;
                runtime.deadline_ms = Some(deadline);
                runtime.remaining_ms = deadline.saturating_sub(now);
            }
            Status::Idle => {
                runtime.deadline_ms = None;
                runtime.total_ms = runtime.phase.idle_total(&runtime.settings);
                runtime.remaining_ms = runtime.total_ms;
            }
            Status::Paused => {
                runtime.deadline_ms = None;
                if runtime.remaining_ms == 0 {
                    runtime.remaining_ms = runtime.total_ms;
                }
            }
        }
        Ok(runtime)
    }

    pub fn to_json(&self) -> R<String> {
        let saved = SavedState {
            version: VERSION,
            settings: self.settings.clone(),
            runtime: SavedRuntime {
                phase: self.phase,
                status: self.status,
                remaining_ms: self.remaining_ms,
                total_ms: self.total_ms,
                deadline_ms: self.deadline_ms,
                cycle_done: self.cycle_done,
                completed: self.completed,
            },
        };
        serde_json::to_string(&saved).map_err(|_| "番茄时钟数据无法保存".into())
    }
}

fn notify_completion(completed: &Completion) {
    notify::push(
        NotificationItem {
            id: String::new(),
            source: "pomodoro".into(),
            app: "番茄时钟".into(),
            app_id: "pomodoro".into(),
            title: completed.title.clone(),
            body: completed.body.clone(),
            icon: String::new(),
            level: "info".into(),
            created: now_ms(),
            silent: false,
        },
        None,
        None,
    );
}

/// Runs on a fixed background cadence independent of window visibility.
pub fn tick(app: &AppHandle) {
    let (snapshot, completed) = {
        let host = app.state::<Host>();
        let mut state = match host.0.lock() {
            Ok(state) => state,
            Err(_) => return,
        };
        if state.safe || !state.cfg.active("pomodoro") {
            return;
        }
        if state.pomodoro.status != Status::Running {
            return;
        }
        let now = now_ms();
        let completed = state.pomodoro.tick(now);
        if completed.is_some() {
            if let Err(error) = state.save_pomodoro() {
                eprintln!("pomodoro save: {error}");
            }
        }
        (state.pomodoro.snapshot(now), completed)
    };
    let _ = app.emit("pomodoro-changed", &snapshot);
    if let Some(completed) = completed {
        notify_completion(&completed);
        let _ = app.emit("pomodoro-completed", &completed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_work(runtime: &mut Runtime, now: &mut u64) {
        runtime.start(*now).unwrap();
        *now += runtime.total_ms;
        let completed = runtime.tick(*now).expect("phase should complete");
        assert_eq!(completed.finished, Phase::Work);
    }

    #[test]
    fn default_is_idle_work_25_minutes() {
        let now = 1_000;
        let runtime = Runtime::default();
        let snap = runtime.snapshot(now);
        assert_eq!(snap.phase, Phase::Work);
        assert_eq!(snap.status, Status::Idle);
        assert_eq!(snap.remaining_ms, 25 * 60_000);
        assert_eq!(snap.total_ms, 25 * 60_000);
    }

    #[test]
    fn pause_and_resume_exclude_paused_time() {
        let mut r = Runtime::default();
        r.start(1_000).unwrap();
        r.pause(1_000 + 60_000).unwrap();
        assert_eq!(r.remaining_at(10_000_000), 24 * 60_000);
        r.resume(10_000_000).unwrap();
        assert_eq!(r.remaining_at(10_000_000 + 30_000), 24 * 60_000 - 30_000);
        assert!(r.tick(10_000_000 + 30_000).is_none());
    }

    #[test]
    fn work_completion_cycles_to_short_then_long_break() {
        let mut r = Runtime::default();
        let mut now = 0;
        for round in 1..=4 {
            run_work(&mut r, &mut now);
            assert_eq!(r.completed, round);
            if round < 4 {
                assert_eq!(r.phase, Phase::ShortBreak);
                assert_eq!(r.cycle_done, round);
                r.start(now).unwrap();
                now += r.total_ms;
                assert_eq!(r.tick(now).unwrap().finished, Phase::ShortBreak);
                assert_eq!(r.phase, Phase::Work);
            } else {
                assert_eq!(r.phase, Phase::LongBreak);
                assert_eq!(r.cycle_done, 4);
                r.start(now).unwrap();
                now += r.total_ms;
                assert_eq!(r.tick(now).unwrap().finished, Phase::LongBreak);
                assert_eq!(r.phase, Phase::Work);
                assert_eq!(r.cycle_done, 0);
            }
        }
    }

    #[test]
    fn auto_start_break_and_work() {
        let mut r = Runtime::default();
        r.settings.auto_start_break = true;
        r.settings.auto_start_work = true;
        r.start(0).unwrap();
        let done = r.tick(25 * 60_000).unwrap();
        assert_eq!(done.next, Phase::ShortBreak);
        assert!(done.auto_started);
        assert_eq!(r.status, Status::Running);
        assert_eq!(r.phase, Phase::ShortBreak);
        assert_eq!(r.remaining_at(25 * 60_000), 5 * 60_000);
    }

    #[test]
    fn skip_work_does_not_count_and_keeps_running_flow() {
        let mut r = Runtime::default();
        r.start(0).unwrap();
        r.skip(10_000).unwrap();
        assert_eq!(r.phase, Phase::ShortBreak);
        assert_eq!(r.completed, 0);
        assert_eq!(r.cycle_done, 0);
        assert_eq!(r.status, Status::Running);
        r.skip(20_000).unwrap();
        assert_eq!(r.phase, Phase::Work);
        assert_eq!(r.status, Status::Running);
    }

    #[test]
    fn skip_long_break_resets_cycle() {
        let mut r = Runtime::default();
        r.phase = Phase::LongBreak;
        r.cycle_done = 4;
        r.skip(0).unwrap();
        assert_eq!(r.phase, Phase::Work);
        assert_eq!(r.cycle_done, 0);
        assert_eq!(r.status, Status::Idle);
    }

    #[test]
    fn settings_apply_to_idle_but_not_running_phase() {
        let mut r = Runtime::default();
        let mut next = r.settings.clone();
        next.work_min = 30;
        r.set_settings(next.clone(), 0).unwrap();
        assert_eq!(r.total_ms, 30 * 60_000);
        assert_eq!(r.remaining_ms, 30 * 60_000);

        r.start(0).unwrap();
        next.work_min = 50;
        next.short_min = 7;
        r.set_settings(next, 60_000).unwrap();
        assert_eq!(r.total_ms, 30 * 60_000);
        assert_eq!(r.remaining_at(60_000), 29 * 60_000);
        let done = r.tick(30 * 60_000).unwrap();
        assert_eq!(done.next, Phase::ShortBreak);
        assert_eq!(r.total_ms, 7 * 60_000);
    }

    #[test]
    fn settings_validation_rejects_out_of_range_values() {
        let mut s = Settings::default();
        s.work_min = 0;
        assert!(s.validate().is_err());
        s.work_min = 181;
        assert!(s.validate().is_err());
        s.work_min = 25;
        s.long_every = 1;
        assert!(s.validate().is_err());
        s.long_every = 13;
        assert!(s.validate().is_err());
    }

    #[test]
    fn long_sleep_settles_only_one_phase() {
        let mut r = Runtime::default();
        r.settings.auto_start_break = true;
        r.start(0).unwrap();
        let done = r.tick(10_000_000).unwrap();
        assert_eq!(done.finished, Phase::Work);
        assert_eq!(r.phase, Phase::ShortBreak);
        assert_eq!(r.status, Status::Running);
        assert_eq!(r.remaining_at(10_000_000), 5 * 60_000);
    }

    #[test]
    fn json_roundtrip_restores_running_deadline() {
        let mut r = Runtime::default();
        r.start(1_000).unwrap();
        let json = r.to_json().unwrap();
        let restored = Runtime::from_json(&json, 1_000 + 60_000).unwrap();
        assert_eq!(restored.status, Status::Running);
        assert_eq!(restored.remaining_at(1_000 + 60_000), 24 * 60_000);
        let restored_later = Runtime::from_json(&json, 99_000_000).unwrap();
        assert_eq!(restored_later.remaining_at(99_000_000), 0);
        let mut expired = restored_later;
        assert!(expired.tick(99_000_000).is_some());
    }

    #[test]
    fn json_rejects_wrong_version_and_invalid_shapes() {
        let r = Runtime::default();
        let json = r.to_json().unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["version"] = 2.into();
        assert!(Runtime::from_json(&value.to_string(), 0).is_err());
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["runtime"]["remainingMs"] = (r.total_ms + 1).into();
        assert!(Runtime::from_json(&value.to_string(), 0).is_err());
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["settings"]["longEvery"] = 0.into();
        assert!(Runtime::from_json(&value.to_string(), 0).is_err());
    }
}
