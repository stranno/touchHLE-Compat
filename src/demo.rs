/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Experimental guest input scripts. No raw device IDs, keystrokes or executable commands.
use crate::gles::{gles11_raw as gl, GLES};
use crate::options::Options;
use crate::window::{Coords, Event, FingerId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Debug, PartialEq, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum Clock {
    Ms,
    Frame,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Header {
    v: u8,
    app: String,
    version: String,
    clock: Clock,
}

type Points = Vec<(u32, f32, f32)>;

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Action {
    Down(Points),
    Move(Points),
    Up(Points),
    Tilt([f32; 3]),
    Shot,
    Wait,
}

type Step = (u64, Action);
fn parse(reader: impl BufRead, app: &str, version: &str) -> Result<(Clock, Vec<Step>), String> {
    let mut lines = reader.lines();
    let line = lines
        .next()
        .ok_or("Missing demo header")?
        .map_err(|e| e.to_string())?;
    let header: Header = serde_json::from_str(&line).map_err(|e| format!("Demo header: {e}"))?;
    if header.v != 1 || header.app != app || header.version != version {
        return Err(format!(
            "Expected demo v1 for {app} {version}, got {header:?}"
        ));
    }
    let mut steps = Vec::new();
    let mut active = HashSet::new();
    let mut last = 0;
    for (i, line) in lines.enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let n = i + 2;
        if line.trim().is_empty() {
            continue;
        }
        let (at, action): Step =
            serde_json::from_str(&line).map_err(|e| format!("Demo line {n}: {e}"))?;
        if at < last || at > u32::MAX as u64 {
            return Err(format!("Invalid demo time on line {n}"));
        }
        last = at;
        match &action {
            Action::Down(p) | Action::Move(p) | Action::Up(p) => {
                let mut ids = HashSet::new();
                if p.is_empty() {
                    return Err(format!("Empty touch on line {n}"));
                }
                for &(id, x, y) in p {
                    if !ids.insert(id)
                        || !x.is_finite()
                        || !y.is_finite()
                        || match action {
                            Action::Down(_) => !active.insert(id),
                            Action::Up(_) => !active.remove(&id),
                            _ => !active.contains(&id),
                        }
                    {
                        return Err(format!("Invalid touch sequence on line {n}"));
                    }
                }
            }
            Action::Tilt(v) if !v.iter().all(|x| x.is_finite()) => {
                return Err(format!("Invalid tilt on line {n}"))
            }
            _ => {}
        }
        steps.push((at, action));
    }
    if !active.is_empty() {
        return Err("Demo ends with a finger down. Add the missing up event.".into());
    }
    if steps.is_empty() {
        return Err("No demo events".into());
    }
    Ok((header.clock, steps))
}

#[derive(Default)]
pub(crate) struct Demo {
    file: Option<File>,
    fingers: HashMap<FingerId, u32>,
    steps: Vec<Step>,
    index: usize,
    start: Option<Instant>,
    at: u64,
    frames: bool,
    repeat: bool,
    tilt: Option<[f32; 3]>,
    pending: bool,
    looped: bool,
    path: PathBuf,
    shots: u32,
}

impl Demo {
    pub fn open(opts: &Options, app: &str, version: &str) -> Result<Self, String> {
        let mut d = Self::default();
        if opts.record.is_some() && opts.replay.is_some() {
            return Err("Choose --record or --replay".into());
        }
        if opts.replay_loop && opts.replay.is_none() {
            return Err("--replay-loop requires --replay".into());
        }
        if opts.demo_frames && opts.record.is_none() {
            return Err("--demo-frames requires --record".into());
        }
        let Some(path) = opts.record.as_ref().or(opts.replay.as_ref()) else {
            return Ok(d);
        };
        d.path = crate::paths::user_data_base_path().join(path);
        if opts.record.is_some() {
            d.frames = opts.demo_frames;
            if d.frames && opts.frame_generation {
                return Err("Disable frame generation for frame scripts".into());
            }
            d.file = Some(
                File::create_new(&d.path)
                    .map_err(|e| format!("Cannot create {:?}: {e}", d.path))?,
            );
            let header = Header {
                v: 1,
                app: app.into(),
                version: version.into(),
                clock: if d.frames { Clock::Frame } else { Clock::Ms },
            };
            writeln!(
                d.file.as_mut().unwrap(),
                "{}",
                serde_json::to_string(&header).unwrap()
            )
            .map_err(|e| e.to_string())?;
            echo!("Recording guest input to {:?}", d.path);
        } else {
            let f = File::open(&d.path).map_err(|e| format!("Cannot open {:?}: {e}", d.path))?;
            let (clock, steps) = parse(BufReader::new(f), app, version)?;
            d.frames = clock == Clock::Frame;
            if d.frames && opts.frame_generation {
                return Err("Disable frame generation for frame scripts".into());
            }
            d.steps = steps;
            d.repeat = opts.replay_loop;
            if d.repeat && d.steps.last().unwrap().0 == 0 {
                return Err("Loop requires a positive duration".into());
            }
            echo!("Replaying {} events from {:?}", d.steps.len(), d.path);
        }
        Ok(d)
    }

    pub fn tick(&mut self) {
        if self.file.is_none() && self.steps.is_empty() {
            return;
        }
        let start = self.start.get_or_insert_with(Instant::now);
        if !self.frames {
            self.at = start.elapsed().as_millis() as u64;
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        if self.frames {
            return None;
        }
        self.start?
            .checked_add(Duration::from_millis(self.steps.get(self.index)?.0))
    }

    fn write(&mut self, action: Action) {
        if let Some(file) = &mut self.file {
            let mut line = serde_json::to_vec(&(self.at, action)).unwrap();
            line.push(b'\n');
            if let Err(e) = file.write_all(&line) {
                echo!("Input recording stopped: {e}");
                self.file = None;
            }
        }
    }

    pub fn live(&mut self, event: &Event) -> bool {
        if self.file.is_some()
            && matches!(
                event,
                Event::Quit | Event::AppWillResignActive | Event::AppWillTerminate
            )
        {
            self.write(Action::Wait);
        }
        let map = match event {
            Event::TouchesDown(p) | Event::TouchesMove(p) | Event::TouchesUp(p) => p,
            _ => return true,
        };
        if !self.steps.is_empty() {
            return false;
        }
        if self.file.is_none() {
            return true;
        }
        let mut points = vec![];
        for (&key, &(x, y)) in map {
            let id = match event {
                Event::TouchesDown(_) if !self.fingers.contains_key(&key) => {
                    let id = (0..)
                        .find(|v| !self.fingers.values().any(|a| a == v))
                        .unwrap();
                    self.fingers.insert(key, id);
                    Some(id)
                }
                Event::TouchesMove(_) => self.fingers.get(&key).copied(),
                Event::TouchesUp(_) => self.fingers.remove(&key),
                _ => None,
            };
            if let Some(id) = id {
                points.push((id, x, y))
            }
        }
        if !points.is_empty() {
            points.sort_by_key(|p| p.0);
            self.write(match event {
                Event::TouchesDown(_) => Action::Down(points),
                Event::TouchesMove(_) => Action::Move(points),
                _ => Action::Up(points),
            });
        }
        true
    }

    pub fn acceleration(&mut self, live: (f32, f32, f32)) -> (f32, f32, f32) {
        if !self.steps.is_empty() {
            let [x, y, z] = self.tilt.unwrap_or([0., 0., -1.]);
            return (x, y, z);
        }
        if self.file.is_some() {
            let v = [live.0, live.1, live.2];
            if self.tilt != Some(v) {
                self.write(Action::Tilt(v));
                self.tilt = Some(v);
            }
        }
        live
    }

    pub fn next_touch(&mut self) -> Option<Event> {
        fn points(p: &Points) -> HashMap<FingerId, Coords> {
            p.iter()
                .map(|&(i, x, y)| (FingerId::Touch(i.into()), (x, y)))
                .collect()
        }
        while !self.steps.is_empty() {
            let Some((at, action)) = self.steps.get(self.index) else {
                return None;
            };
            if *at > self.at {
                return None;
            }
            self.index += 1;
            match action {
                Action::Down(p) => return Some(Event::TouchesDown(points(p))),
                Action::Move(p) => return Some(Event::TouchesMove(points(p))),
                Action::Up(p) => return Some(Event::TouchesUp(points(p))),
                Action::Tilt(v) => self.tilt = Some(*v),
                Action::Shot => self.pending = !self.looped,
                Action::Wait => {}
            }
        }
        None
    }

    // Let UIAccelerometer consume the last sample before returning control.
    pub fn finish_tick(&mut self) {
        if self.steps.is_empty() || self.index < self.steps.len() {
            return;
        }
        if self.repeat {
            self.start = Some(Instant::now());
            self.at = 0;
            self.index = 0;
            self.tilt = None;
            self.looped = true;
        } else {
            self.steps.clear();
            echo!("Replay complete. Live input restored.");
        }
    }

    /// Called after drawing the final viewport, before the window swap.
    pub unsafe fn present(&mut self, gles: &mut dyn GLES, (x, y, w, h): (u32, u32, u32, u32)) {
        if self.frames && self.start.is_some() {
            self.at += 1;
        }
        if !std::mem::take(&mut self.pending) {
            return;
        }
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4096 * 2160 {
            echo!("Skipping invalid or oversized demo capture");
            return;
        }
        let mut data = vec![0u8; (w * h * 4) as usize];
        let mut alignment = 4;
        gles.GetIntegerv(gl::PACK_ALIGNMENT, &mut alignment);
        gles.PixelStorei(gl::PACK_ALIGNMENT, 4);
        gles.ReadPixels(
            x as _,
            y as _,
            w as _,
            h as _,
            gl::RGBA,
            gl::UNSIGNED_BYTE,
            data.as_mut_ptr().cast(),
        );
        gles.PixelStorei(gl::PACK_ALIGNMENT, alignment);
        // Both GL and a positive-height BMP store bottom rows first.
        for pixel in data.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let mut header = [0u8; 54];
        header[..2].copy_from_slice(b"BM");
        for (off, v) in [
            (2, 54 + w * h * 4),
            (10, 54),
            (14, 40),
            (18, w),
            (22, h),
            (26, 1),
            (28, 32),
        ] {
            header[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        self.shots += 1;
        let path = self.path.with_extension(format!("{:04}.bmp", self.shots));
        match File::create_new(&path).and_then(|mut f| {
            f.write_all(&header)?;
            f.write_all(&data)
        }) {
            Ok(()) => echo!("Demo capture: {:?}", path),
            Err(e) => echo!("Cannot save {:?}: {e}", path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = r#"{"v":1,"app":"game","version":"1","clock":"frame"}"#;

    #[test]
    fn reject_invalid_scripts_before_playing() {
        for body in [
            r#"[0,{"up":[[0,0,0]]}]"#,
            r#"[0,{"down":[[0,1,1]]}]"#,
            r#"[0,{"move":[[3,1,1]]}]"#,
            "[2,\"wait\"]\n[1,\"shot\"]",
            r#"[0,{"down":[[0,1,1],[0,2,2]]}]"#,
            r#"[0,"unknown"]"#,
        ] {
            assert!(parse(format!("{HEADER}\n{body}").as_bytes(), "game", "1").is_err());
        }
        let valid = format!("{HEADER}\n[2,\"wait\"]");
        assert!(parse(valid.as_bytes(), "other", "1").is_err());
        assert!(parse(valid.as_bytes(), "game", "2").is_err());
    }

    #[test]
    fn multi_touch_tilt_and_loop() {
        let input = format!(
            r#"{HEADER}
[1,{{"down":[[0,1,2],[5,4,3]]}}]
[2,{{"move":[[5,7,9]]}}]
[2,{{"tilt":[0,1,0]}}]
[3,{{"up":[[0,1,2],[5,7,9]]}}]"#
        );
        let (clock, steps) = parse(input.as_bytes(), "game", "1").unwrap();
        assert_eq!(clock, Clock::Frame);
        let mut d = Demo {
            frames: true,
            repeat: true,
            steps,
            ..Demo::default()
        };
        assert!(d.live(&Event::Quit));
        assert!(!d.live(&Event::TouchesDown(HashMap::new())));
        assert!(d.next_touch().is_none());
        d.at = 1;
        assert!(matches!(d.next_touch(),Some(Event::TouchesDown(p)) if p.len()==2));
        d.at = 2;
        assert!(
            matches!(d.next_touch(),Some(Event::TouchesMove(p)) if p[&FingerId::Touch(5)]==(7.,9.))
        );
        assert!(d.next_touch().is_none());
        assert_eq!(d.acceleration((0., 0., 0.)), (0., 1., 0.));
        d.at = 3;
        assert!(matches!(d.next_touch(), Some(Event::TouchesUp(_))));
        d.finish_tick();
        assert_eq!((d.index, d.at), (0, 0));
        assert!(d.tilt.is_none());
        d.repeat = false;
        d.at = 4;
        while d.next_touch().is_some() {}
        d.finish_tick();
        assert!(d.live(&Event::TouchesDown(HashMap::new())));
    }

    #[test]
    fn shipped_scripts_match_their_targets() {
        parse(
            &include_bytes!("../dev-docs/demos/Pole-Position.jsonl")[..],
            "com.namconetworks.PPRemix",
            "1.0.0",
        )
        .unwrap();
        parse(
            &include_bytes!("../dev-docs/demos/Moonlight-Options.jsonl")[..],
            "com.midnightmartian.moonlightmahjong",
            "2.0.1",
        )
        .unwrap();
    }
}

// Quick options only lists matching scripts in the user data directory.
// Read one bounded header per file, leaving full validation to Demo::open.
fn script_clock(path: &std::path::Path, app: &str, version: &str) -> Option<Clock> {
    use std::io::Read;
    let mut line = String::new();
    let mut reader = BufReader::new(File::open(path).ok()?.take(4096));
    reader.read_line(&mut line).ok()?;
    let header: Header = serde_json::from_str(&line).ok()?;
    (header.v == 1 && header.app == app && header.version == version).then_some(header.clock)
}
pub(crate) fn scripts(app: &str, version: &str) -> Vec<String> {
    let mut names = vec![];
    if let Ok(files) = std::fs::read_dir(crate::paths::user_data_base_path()) {
        for file in files.flatten() {
            if !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(name) = file.file_name().into_string() else {
                continue;
            };
            if name.ends_with(".jsonl") && script_clock(&file.path(), app, version).is_some() {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

pub(crate) fn apply_picker(opts: &mut Options, app: &str, version: &str, mode: &str) {
    opts.record = None;
    opts.replay = None;
    opts.replay_loop = false;
    opts.demo_frames = false;
    match mode {
        "Off" => {}
        "Record time" | "Record frames" => {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            opts.record = Some(format!("Demo-{stamp}.jsonl").into());
            opts.demo_frames = mode == "Record frames";
            if opts.demo_frames {
                opts.frame_generation = false;
            }
        }
        _ => {
            let Some((kind, name)) = mode.split_once(':') else {
                return;
            };
            let path = std::path::Path::new(name);
            if !matches!(kind, "Play" | "Loop")
                || !name.ends_with(".jsonl")
                || path.file_name() != Some(path.as_os_str())
            {
                return;
            }
            let full = crate::paths::user_data_base_path().join(path);
            let Some(clock) = script_clock(&full, app, version) else {
                echo!("Quick options: missing or incompatible input script. Launching with live input.");
                return;
            };
            opts.replay = Some(path.into());
            opts.replay_loop = kind == "Loop";
            if clock == Clock::Frame {
                opts.frame_generation = false;
            }
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::*;
    #[test]
    fn filter_by_exact_game_and_clock() {
        let path = std::path::Path::new("dev-docs/demos/Pole-Position-Start.jsonl");
        let game = "com.namconetworks.PPRemix";
        assert_eq!(script_clock(path, game, "1.0.0"), Some(Clock::Frame));
        assert_eq!(script_clock(path, game, "1.0.1"), None);
        assert_eq!(script_clock(path, "other", "1.0.0"), None);
    }
    #[test]
    fn recording_disables_conflicts_and_off_clears_mode() {
        let mut o = Options::default();
        o.frame_generation = true;
        o.replay = Some("old.jsonl".into());
        o.replay_loop = true;
        apply_picker(&mut o, "app", "1", "Record frames");
        assert!(o.record.is_some() && o.demo_frames && !o.frame_generation);
        assert!(o.replay.is_none() && !o.replay_loop);
        apply_picker(&mut o, "app", "1", "Off");
        assert!(o.record.is_none() && !o.demo_frames);
    }
}
