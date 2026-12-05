//! `VideoRenderer` and `VideoEncoder`: the piano roll's frames go raw into FFmpeg, which encodes
//! them; the mixdown is muxed in once both are done. FFmpeg is only the one set in the
//! preferences (B-05).

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gpui::{AsyncApp, Task, WeakEntity, WindowHandle};
use openutau_core::util::time_axis::TimeAxis;

use crate::video_raster::{Frame, Rasterizer};
use crate::views::main_window::MainWindow;
use crate::views::piano_roll::PianoRoll;

/// `VideoExportViewModel.Resolution` of `ResolutionIndex`.
pub fn resolution(index: usize) -> f32 {
    match index {
        0 => 0.5,
        2 => 2.0,
        _ => 1.0,
    }
}

/// `VideoExportViewModel.Fps` of `FpsIndex`.
pub fn fps(index: usize) -> u32 {
    match index {
        0 => 30,
        1 => 60,
        2 => 144,
        _ => 60,
    }
}

pub fn total_frames(duration_ms: f64, fps: u32) -> usize {
    ((duration_ms / 1000.0 * fps as f64).ceil() as usize).max(1)
}

pub fn frame_ms(index: usize, fps: u32) -> f64 {
    index as f64 * 1000.0 / fps as f64
}

/// The piano roll's size at `scale`, even as yuv420p needs; `None` when too small to encode.
pub fn frame_size(width: f32, height: f32, scale: f32) -> Option<(u32, u32)> {
    let width = (width * scale) as i32 & !1;
    let height = (height * scale) as i32 & !1;
    (width >= 2 && height >= 2).then_some((width as u32, height as u32))
}

pub fn resolve_ffmpeg(preference: &str) -> Option<PathBuf> {
    let path = PathBuf::from(preference);
    (!preference.is_empty() && path.is_file()).then_some(path)
}

pub const FFMPEG_NOT_FOUND: &str = "ffmpeg not found. Please set its path in Preferences.";

pub const SOFTWARE: &str = "-c:v libx264 -preset ultrafast -crf 20 -threads 0";

const HARDWARE: [&str; 3] = [
    "-c:v h264_nvenc -preset p1 -tune ll -rc vbr -cq 21 -b:v 0",
    "-c:v h264_qsv -preset veryfast -global_quality 21",
    "-c:v h264_amf -quality speed -rc cqp -qp_i 21 -qp_p 21",
];

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// `VideoEncoder.SelectAsync`: the first hardware encoder that works, else libx264, remembered
/// per FFmpeg.
pub fn select_codec(ffmpeg: &Path) -> String {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(cached) = cache.lock().unwrap().get(ffmpeg) {
        return cached.clone();
    }
    let chosen = HARDWARE.into_iter().find(|codec| probe(ffmpeg, codec)).unwrap_or(SOFTWARE).to_string();
    cache.lock().unwrap().insert(ffmpeg.to_path_buf(), chosen.clone());
    chosen
}

fn probe(ffmpeg: &Path, codec: &str) -> bool {
    let mut args = split("-hide_banner -loglevel error -f lavfi -i color=c=black:s=320x240:r=30:d=0.2 -frames:v 4");
    args.extend(split(codec));
    args.extend(split("-pix_fmt yuv420p -f null -"));
    let mut command = command(ffmpeg, &args);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < PROBE_TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn split(args: &str) -> Vec<String> {
    args.split_whitespace().map(str::to_string).collect()
}

fn command(ffmpeg: &Path, args: &[String]) -> Command {
    let mut command = Command::new(ffmpeg);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn encode_args(width: u32, height: u32, fps: u32, codec: &str, output: &Path) -> Vec<String> {
    let mut args = split(&format!("-y -f rawvideo -pix_fmt bgra -s {width}x{height} -framerate {fps} -i - -an"));
    args.extend(split(codec));
    args.extend(split("-pix_fmt yuv420p -sws_flags fast_bilinear"));
    args.push(output.to_string_lossy().into_owned());
    args
}

pub fn mux_args(video: &Path, wav: Option<&Path>, output: &Path) -> Vec<String> {
    let mut args = vec!["-y".to_string(), "-i".to_string(), video.to_string_lossy().into_owned()];
    match wav {
        Some(wav) => {
            args.extend(["-i".to_string(), wav.to_string_lossy().into_owned()]);
            args.extend(split("-c:v copy -c:a aac -b:a 192k -shortest"));
        }
        None => args.extend(split("-c:v copy -an")),
    }
    args.extend(split("-movflags +faststart"));
    args.push(output.to_string_lossy().into_owned());
    args
}

/// `video_temp.wav` and `video_temp.mp4` in the cache, and the muxed file beside the target
/// until it replaces the target.
pub struct TempFiles {
    pub wav: PathBuf,
    pub video: PathBuf,
    pub output: PathBuf,
    pub target: PathBuf,
}

impl TempFiles {
    pub fn new(cache_dir: &Path, target: &Path) -> Self {
        let name = target.file_stem().map_or_else(|| "video".to_string(), |stem| stem.to_string_lossy().into_owned());
        let output = target.with_file_name(format!("{name}.exporting.mp4"));
        TempFiles { wav: cache_dir.join("video_temp.wav"), video: cache_dir.join("video_temp.mp4"), output, target: target.to_path_buf() }
    }

    pub fn clear(&self) {
        for path in [&self.wav, &self.video, &self.output] {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn commit(&self) -> Result<(), String> {
        std::fs::rename(&self.output, &self.target).map_err(|e| format!("Failed to write {}: {e}", self.target.display()))
    }
}

/// What takes the raw frames: FFmpeg, or a stand-in in tests.
pub trait Encoder: Send {
    fn input(&mut self) -> &mut dyn Write;
    /// Ends the input and waits; the error carries FFmpeg's last lines.
    fn finish(self: Box<Self>) -> Result<(), String>;
    /// Stops at once; returns what the encoder last said.
    fn kill(self: Box<Self>) -> String;
}

pub struct Ffmpeg {
    child: Child,
    stdin: Option<ChildStdin>,
    tail: Arc<Mutex<VecDeque<String>>>,
    reader: Option<JoinHandle<()>>,
}

impl Ffmpeg {
    pub fn start(ffmpeg: &Path, args: &[String], with_input: bool) -> io::Result<Self> {
        let mut command = command(ffmpeg, args);
        command.stdin(if with_input { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let reader = child.stderr.take().map(|stderr| {
            let tail = tail.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if line.is_empty() {
                        continue;
                    }
                    let mut tail = tail.lock().unwrap();
                    tail.push_back(line);
                    while tail.len() > 20 {
                        tail.pop_front();
                    }
                }
            })
        });
        Ok(Ffmpeg { stdin: child.stdin.take(), child, tail, reader })
    }

    fn tail(&mut self) -> String {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        let tail = self.tail.lock().unwrap();
        tail.iter().skip(tail.len().saturating_sub(6)).cloned().collect::<Vec<_>>().join("\n")
    }

    /// `Mux`.
    pub fn run(ffmpeg: &Path, args: &[String]) -> Result<(), String> {
        let process = Ffmpeg::start(ffmpeg, args, false).map_err(|e| format!("Failed to start ffmpeg: {e}"))?;
        Box::new(process).finish().map_err(|tail| format!("ffmpeg mux failed:\n{tail}"))
    }
}

impl Encoder for Ffmpeg {
    fn input(&mut self) -> &mut dyn Write {
        self.stdin.as_mut().expect("started with an input")
    }

    fn finish(mut self: Box<Self>) -> Result<(), String> {
        drop(self.stdin.take());
        let status = self.child.wait().map_err(|e| e.to_string())?;
        let tail = self.tail();
        if status.success() {
            Ok(())
        } else {
            Err(tail)
        }
    }

    fn kill(mut self: Box<Self>) -> String {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.tail()
    }
}

/// `RenderMixdown` of the export, on its own thread; `stop` cancels it.
pub struct AudioRender {
    thread: JoinHandle<bool>,
    stop: Box<dyn FnOnce() + Send>,
}

impl AudioRender {
    pub fn spawn(render: impl FnOnce() -> bool + Send + 'static, stop: impl FnOnce() + Send + 'static) -> Self {
        AudioRender { thread: std::thread::spawn(render), stop: Box::new(stop) }
    }

    fn wait(self) -> bool {
        self.thread.join().unwrap_or(false)
    }

    fn stop(self) {
        (self.stop)();
        let _ = self.thread.join();
    }
}

/// Paints the frames and hands them to the encoder.
pub struct FrameWriter {
    raster: Rasterizer,
    encoder: Box<dyn Encoder>,
    buffer: Vec<u8>,
}

impl FrameWriter {
    pub fn new(raster: Rasterizer, encoder: Box<dyn Encoder>) -> Self {
        FrameWriter { raster, encoder, buffer: Vec::new() }
    }

    pub fn write(&mut self, frame: &Frame) -> io::Result<()> {
        self.raster.render(frame);
        self.raster.bgra(&mut self.buffer);
        self.encoder.input().write_all(&self.buffer)
    }

    /// Cancelled: nothing is left behind.
    pub fn cancel(self, files: &TempFiles, audio: AudioRender) {
        self.encoder.kill();
        audio.stop();
        files.clear();
    }

    /// A frame could not be written; returns the error with FFmpeg's last lines.
    pub fn fail(self, files: &TempFiles, audio: AudioRender, error: &str) -> String {
        let tail = self.encoder.kill();
        audio.stop();
        files.clear();
        format!("ffmpeg video encode failed: {error}\n{tail}")
    }

    /// Ends the video, muxes the mixdown in when it rendered and puts the result in place.
    pub fn complete(
        self,
        files: &TempFiles,
        audio: AudioRender,
        mux: impl FnOnce(Option<&Path>) -> Result<(), String>,
    ) -> Result<(), String> {
        let result = match self.encoder.finish() {
            Err(tail) => {
                audio.stop();
                Err(format!("ffmpeg video encode failed:\n{tail}"))
            }
            Ok(()) if !files.video.is_file() => {
                audio.stop();
                Err("ffmpeg video encode failed: no video was written.".to_string())
            }
            Ok(()) => {
                let has_audio = audio.wait() && files.wav.is_file();
                mux(has_audio.then_some(files.wav.as_path())).and_then(|()| files.commit())
            }
        };
        files.clear();
        result
    }
}

pub struct Job {
    pub ffmpeg: PathBuf,
    pub files: TempFiles,
    pub audio: AudioRender,
    pub size: (u32, u32),
    pub scale: f32,
    pub fps: u32,
    pub family: &'static str,
    pub time_axis: TimeAxis,
    pub total_frames: usize,
    pub cancel: Arc<AtomicBool>,
}

pub enum Outcome {
    Exported(Duration),
    Cancelled,
    Failed(String),
}

/// The frame loop of `RenderVideoAsync`: the piano roll steps and draws on this thread while
/// the previous frame is painted and written on a worker.
pub async fn run(job: Job, piano_roll: WindowHandle<PianoRoll>, main: WeakEntity<MainWindow>, cx: &mut AsyncApp) -> Outcome {
    let Job { ffmpeg, files, audio, size: (width, height), scale, fps, family, time_axis, total_frames, cancel } = job;
    let started = Instant::now();
    let executor = cx.background_executor().clone();
    let probe_ffmpeg = ffmpeg.clone();
    let codec = executor.spawn(async move { select_codec(&probe_ffmpeg) }).await;
    log::info!("Video export {width}x{height} {fps}fps: {codec}");
    let args = encode_args(width, height, fps, &codec, &files.video);
    let encoder_ffmpeg = ffmpeg.clone();
    let writer = executor
        .spawn(async move {
            let raster = Rasterizer::new(width, height, scale, family).ok_or("Failed to create the frame buffer.")?;
            let encoder = Ffmpeg::start(&encoder_ffmpeg, &args, true).map_err(|e| format!("Failed to start ffmpeg: {e}"))?;
            Ok::<_, String>(FrameWriter::new(raster, Box::new(encoder)))
        })
        .await;
    let mut writer = match writer {
        Ok(writer) => Some(writer),
        Err(error) => {
            executor.spawn(async move {
                audio.stop();
                files.clear();
            })
            .await;
            return Outcome::Failed(error);
        }
    };

    let step = Duration::from_secs_f64(1.0 / fps as f64);
    let mut pending: Option<Task<(FrameWriter, io::Result<()>)>> = None;
    let mut failure: Option<String> = None;
    for index in 0..total_frames {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let tick = time_axis.ms_pos_to_tick_pos(frame_ms(index, fps));
        let frame = piano_roll.update(cx, |piano_roll, window, cx| piano_roll.video_frame(tick, step, window, cx)).ok().flatten();
        let Some(frame) = frame else {
            failure = Some("The piano roll was closed.".to_string());
            break;
        };
        if let Some(task) = pending.take() {
            let (returned, result) = task.await;
            writer = Some(returned);
            if let Err(e) = result {
                failure = Some(e.to_string());
                break;
            }
        }
        let mut current = writer.take().expect("each write hands the writer back");
        pending = Some(executor.spawn(async move {
            let result = current.write(&frame);
            (current, result)
        }));
        if index % 15 == 0 {
            let done = index + 1;
            let elapsed = started.elapsed().as_secs_f64();
            let eta = (elapsed / done as f64 * (total_frames - done) as f64) as u64;
            let percent = done as f64 * 100.0 / total_frames as f64;
            let status = format!("{done} / {total_frames}  ({percent:.0}%)  ~{:02}:{:02}", eta / 60, eta % 60);
            let _ = piano_roll.update(cx, |piano_roll, _, cx| piano_roll.set_video_status(status, cx));
            let _ = main.update(cx, |main, cx| main.show_progress(percent, "Rendering video...".to_string(), cx));
        }
    }
    if let Some(task) = pending.take() {
        let (returned, result) = task.await;
        writer = Some(returned);
        if let (Err(e), None) = (result, &failure) {
            failure = Some(e.to_string());
        }
    }
    let writer = writer.expect("the last write handed the writer back");
    let cancelled = cancel.load(Ordering::SeqCst);
    executor
        .spawn(async move {
            if let Some(error) = failure {
                return Outcome::Failed(writer.fail(&files, audio, &error));
            }
            if cancelled {
                writer.cancel(&files, audio);
                return Outcome::Cancelled;
            }
            match writer.complete(&files, audio, |wav| Ffmpeg::run(&ffmpeg, &mux_args(&files.video, wav, &files.output))) {
                Ok(()) => Outcome::Exported(started.elapsed()),
                Err(error) => Outcome::Failed(error),
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::paint::{DrawList, Layer, Rect};
    use std::fs::File;

    #[test]
    fn frames_cover_the_song_at_the_frame_rate() {
        assert_eq!(total_frames(10_000.0, 30), 300);
        assert_eq!(total_frames(10_001.0, 30), 301);
        assert_eq!(total_frames(0.0, 60), 1);
        assert_eq!(frame_ms(150, 30), 5000.0);
        assert_eq!((fps(0), fps(1), fps(2)), (30, 60, 144));
    }

    #[test]
    fn the_resolution_scales_the_piano_roll_to_even_sizes() {
        assert_eq!((resolution(0), resolution(1), resolution(2)), (0.5, 1.0, 2.0));
        assert_eq!(frame_size(1201.0, 651.0, 1.0), Some((1200, 650)));
        assert_eq!(frame_size(1201.0, 651.0, 0.5), Some((600, 324)));
        assert_eq!(frame_size(1201.0, 651.0, 2.0), Some((2402, 1302)));
        assert_eq!(frame_size(1.0, 100.0, 1.0), None);
    }

    #[test]
    fn only_an_existing_ffmpeg_from_the_preferences_is_used() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(resolve_ffmpeg(""), None);
        assert_eq!(resolve_ffmpeg(&dir.path().join("ffmpeg.exe").to_string_lossy()), None);
        assert_eq!(resolve_ffmpeg(&dir.path().to_string_lossy()), None);
        let exe = dir.path().join("ffmpeg.exe");
        File::create(&exe).unwrap();
        assert_eq!(resolve_ffmpeg(&exe.to_string_lossy()), Some(exe));
    }

    #[test]
    fn the_arguments_are_those_of_the_original() {
        let args = encode_args(640, 360, 30, SOFTWARE, Path::new("v.mp4")).join(" ");
        assert_eq!(
            args,
            "-y -f rawvideo -pix_fmt bgra -s 640x360 -framerate 30 -i - -an -c:v libx264 -preset ultrafast -crf 20 -threads 0 -pix_fmt yuv420p -sws_flags fast_bilinear v.mp4"
        );
        let mux = mux_args(Path::new("v.mp4"), Some(Path::new("a.wav")), Path::new("o.mp4")).join(" ");
        assert_eq!(mux, "-y -i v.mp4 -i a.wav -c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart o.mp4");
        let silent = mux_args(Path::new("v.mp4"), None, Path::new("o.mp4")).join(" ");
        assert_eq!(silent, "-y -i v.mp4 -c:v copy -an -movflags +faststart o.mp4");
    }

    /// Writes the frames to the temporary video as FFmpeg would.
    struct FakeEncoder(File);

    impl Encoder for FakeEncoder {
        fn input(&mut self) -> &mut dyn Write {
            &mut self.0
        }

        fn finish(self: Box<Self>) -> Result<(), String> {
            Ok(())
        }

        fn kill(self: Box<Self>) -> String {
            String::new()
        }
    }

    fn test_frame(x: f32) -> Frame {
        let mut layer = Layer::default();
        layer.rect(Rect::new(x, 4.0, 8.0, 8.0), gpui::rgb(0x4EA6EA));
        Frame {
            background: gpui::rgb(0x000000),
            below: DrawList { layers: vec![layer] },
            images: Vec::new(),
            above: DrawList::default(),
        }
    }

    fn fake_audio(files: &TempFiles, stopped: Arc<AtomicBool>) -> AudioRender {
        let wav = files.wav.clone();
        AudioRender::spawn(move || std::fs::write(wav, b"RIFF").is_ok(), move || stopped.store(true, Ordering::SeqCst))
    }

    fn fake_writer(files: &TempFiles) -> FrameWriter {
        let raster = Rasterizer::new(64, 32, 1.0, "Segoe UI").unwrap();
        FrameWriter::new(raster, Box::new(FakeEncoder(File::create(&files.video).unwrap())))
    }

    #[test]
    fn cancelling_leaves_no_files_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("song.mp4");
        let files = TempFiles::new(dir.path(), &target);
        let stopped = Arc::new(AtomicBool::new(false));
        let audio = fake_audio(&files, stopped.clone());
        let mut writer = fake_writer(&files);
        for i in 0..3 {
            writer.write(&test_frame(i as f32 * 8.0)).unwrap();
        }
        assert_eq!(std::fs::metadata(&files.video).unwrap().len(), 3 * 64 * 32 * 4);
        std::fs::write(&files.output, b"partial").unwrap();
        writer.cancel(&files, audio);
        assert!(stopped.load(Ordering::SeqCst));
        for path in [&files.wav, &files.video, &files.output, &target] {
            assert!(!path.exists(), "{} was left", path.display());
        }
    }

    #[test]
    fn a_finished_export_replaces_the_target_and_clears_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("song.mp4");
        std::fs::write(&target, b"old").unwrap();
        let files = TempFiles::new(dir.path(), &target);
        let audio = fake_audio(&files, Arc::new(AtomicBool::new(false)));
        let mut writer = fake_writer(&files);
        writer.write(&test_frame(0.0)).unwrap();
        let output = files.output.clone();
        let video = files.video.clone();
        writer
            .complete(&files, audio, |wav| {
                assert!(wav.is_some());
                std::fs::copy(&video, &output).map(|_| ()).map_err(|e| e.to_string())
            })
            .unwrap();
        assert_eq!(std::fs::metadata(&target).unwrap().len(), 64 * 32 * 4);
        for path in [&files.wav, &files.video, &files.output] {
            assert!(!path.exists(), "{} was left", path.display());
        }
    }

    #[test]
    fn a_failed_mux_leaves_the_old_target_alone() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("song.mp4");
        std::fs::write(&target, b"old").unwrap();
        let files = TempFiles::new(dir.path(), &target);
        let audio = fake_audio(&files, Arc::new(AtomicBool::new(false)));
        let writer = fake_writer(&files);
        let error = writer.complete(&files, audio, |_| Err("ffmpeg mux failed".to_string())).unwrap_err();
        assert_eq!(error, "ffmpeg mux failed");
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert!(!files.video.exists() && !files.wav.exists());
    }

    fn find_on_path(name: &str) -> Option<PathBuf> {
        let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(&exe)).find(|path| path.is_file())
    }

    fn silent_wav(path: &Path, seconds: u32) {
        let rate = 44100u32;
        let data_len = rate * seconds * 4;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(bytes.len() + data_len as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    /// With FFmpeg on PATH, a 2 s export at 30 fps has 60 frames and lasts 2 s.
    #[test]
    fn ffmpeg_on_path_makes_a_playable_mp4() {
        let (Some(ffmpeg), Some(ffprobe)) = (find_on_path("ffmpeg"), find_on_path("ffprobe")) else {
            eprintln!("ffmpeg or ffprobe is not on PATH; skipped");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("song.mp4");
        let files = TempFiles::new(dir.path(), &target);
        let (fps, seconds) = (30, 2);
        let wav = files.wav.clone();
        let audio = AudioRender::spawn(move || {
            silent_wav(&wav, seconds);
            true
        }, || {});
        let encoder = Ffmpeg::start(&ffmpeg, &encode_args(64, 32, fps, SOFTWARE, &files.video), true).unwrap();
        let mut writer = FrameWriter::new(Rasterizer::new(64, 32, 1.0, "Segoe UI").unwrap(), Box::new(encoder));
        let total = total_frames(seconds as f64 * 1000.0, fps);
        for i in 0..total {
            writer.write(&test_frame((i % 56) as f32)).unwrap();
        }
        let (video, output) = (files.video.clone(), files.output.clone());
        writer.complete(&files, audio, |wav| Ffmpeg::run(&ffmpeg, &mux_args(&video, wav, &output))).unwrap();

        let probe = Command::new(&ffprobe)
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=nb_read_frames:format=duration", "-of", "default=nw=1"])
            .arg(&target)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&probe.stdout).to_string();
        eprintln!("ffprobe: {}", text.replace('\n', " "));
        let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).map(str::trim).unwrap_or_default().to_string();
        assert_eq!(value("nb_read_frames="), total.to_string());
        let duration: f64 = value("duration=").parse().unwrap();
        assert!((duration - seconds as f64).abs() < 0.1, "duration {duration}");
    }
}
