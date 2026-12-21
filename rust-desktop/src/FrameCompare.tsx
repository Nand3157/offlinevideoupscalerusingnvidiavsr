import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Alert, Box, Button, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle,
  IconButton, MenuItem, Slider, Stack, TextField, Tooltip, Typography,
} from "@mui/material";
import FullscreenIcon from "@mui/icons-material/Fullscreen";
import FullscreenExitIcon from "@mui/icons-material/FullscreenExit";
import FirstPageIcon from "@mui/icons-material/FirstPage";
import LastPageIcon from "@mui/icons-material/LastPage";
import ChevronLeftIcon from "@mui/icons-material/ChevronLeft";
import ChevronRightIcon from "@mui/icons-material/ChevronRight";
import RestartAltIcon from "@mui/icons-material/RestartAlt";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

type Info = { fps: number; frames: number; duration: number; sourceFps: number; width: number; height: number };
type Props = { source: string; output: string; start: number; ffmpeg: string; ffprobe: string; onClose: () => void };
type View = "side" | "wipe" | "source" | "output";
type Point = { x: number; y: number };
const zero: Point = { x: 0, y: 0 };
const clock = (t: number) => {
  const mins = Math.floor(t / 60);
  return `${mins.toString().padStart(2,"0")}:${Math.floor(t % 60).toString().padStart(2,"0")}.${Math.floor((t % 1) * 1000).toString().padStart(3,"0")}`;
};

function Pane({ images, view, wipe, zoom, pan, setPan }: {
  images: string[]; view: View; wipe: number; zoom: number; pan: Point; setPan: (p: Point) => void;
}) {
  const drag = useRef<{ x: number; y: number; pan: Point } | null>(null);
  const image = (index: number) => <Box component="img" draggable={false} src={images[index]} alt={index ? "Output frame" : "Source frame"}
    sx={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "contain",
      transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`, userSelect: "none", pointerEvents: "none" }} />;
  return <Box sx={{ position: "relative", minHeight: 0, minWidth: 0, flex: 1, bgcolor: "#080b0f",
    overflow: "hidden", borderRadius: 1, border: "1px solid", borderColor: "divider", touchAction: "none",
    cursor: zoom > 1 ? "grab" : "default" }}
    onPointerDown={e => { if (zoom <= 1) return; drag.current = { x:e.clientX, y:e.clientY, pan }; e.currentTarget.setPointerCapture(e.pointerId); }}
    onPointerMove={e => { if (drag.current) setPan({ x: drag.current.pan.x + e.clientX - drag.current.x, y: drag.current.pan.y + e.clientY - drag.current.y }); }}
    onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}>
    {images.length === 2 && (view === "wipe" ? <>
      {image(1)}<Box sx={{ position: "absolute", inset: 0, clipPath: `inset(0 ${100-wipe}% 0 0)` }}>{image(0)}</Box>
      <Box sx={{ position: "absolute", top: 0, bottom: 0, left: `${wipe}%`, width: "2px", bgcolor: "#fff", pointerEvents: "none" }} />
    </> : image(view === "output" ? 1 : 0))}
  </Box>;
}

export default function FrameCompare({ source, output, start, ffmpeg, ffprobe, onClose }: Props) {
  const [info, setInfo] = useState<Info | null>(null);
  const [frame, setFrame] = useState(0);
  const [fps, setFps] = useState(24);
  const [offset, setOffset] = useState(0);
  const [view, setView] = useState<View>("side");
  const [wipe, setWipe] = useState(50);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState<Point>(zero);
  const [width, setWidth] = useState(1920);
  const [full, setFull] = useState(false);
  const [images, setImages] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [playback, setPlayback] = useState("");
  const [rendering, setRendering] = useState(false);
  const [playZoom, setPlayZoom] = useState(1);
  const cache = useRef(new Map<string, string[]>());
  const request = useRef(0);
  const nativeChanged = useRef(false);
  const total = Math.max(1, info ? (Math.abs(fps-info.fps) < 0.0001 ? info.frames : Math.round(info.duration * fps)) : 1);
  const last = total - 1;
  useEffect(() => {
    let alive = true;
    if (!ffmpeg || !ffprobe) { setError("Configure ffmpeg and ffprobe in Tool settings first."); return; }
    setLoading(true);
    invoke<Info>("compare_info", { ffprobe, source, outputFile: output }).then(data => {
      if (alive) { setInfo(data); setFps(data.fps); setError(""); }
    }).catch(e => { if (alive) setError(String(e)); }).finally(() => { if (alive) setLoading(false); });
    return () => { alive = false; };
  }, [ffmpeg, ffprobe, source, output]);
  useEffect(() => {
    if (!info || fps <= 0) return;
    const id = ++request.current;
    const outTime = frame / fps;
    const srcTime = Math.max(0, start + (frame + offset) / fps);
    const key = `${frame}:${fps}:${offset}:${width}`;
    const cached = cache.current.get(key);
    if (cached) { setImages(cached); setLoading(false); setError(""); return; }
    setLoading(true);
    const timer = window.setTimeout(() => {
      invoke<string[]>("compare_frames", { ffmpeg, source, outputFile: output, sourceTime: srcTime,
        outputTime: outTime, maxWidth: width }).then(pair => {
        if (request.current !== id) return;
        const c = cache.current;
        c.set(key, pair);
        while (c.size > 6) c.delete(c.keys().next().value!);
        setImages(pair); setError(""); setLoading(false);
      }).catch(e => { if (request.current === id) { setError(String(e)); setLoading(false); } });
    }, 100);
    return () => { window.clearTimeout(timer); ++request.current; };
  }, [info, frame, fps, offset, width, start, ffmpeg, source, output]);
  useEffect(() => { setFrame(f => Math.min(f, last)); }, [last]);
  const setFullscreen = useCallback(async (enable: boolean) => {
    try {
      const win = getCurrentWindow();
      if (enable) {
        if (!(await win.isFullscreen())) { await win.setFullscreen(true); nativeChanged.current = true; }
      } else if (nativeChanged.current) {
        await win.setFullscreen(false); nativeChanged.current = false;
      }
      setFull(enable);
    } catch (e) { setError(`Fullscreen: ${String(e)}`); }
  }, []);
  useEffect(() => () => {
    if (nativeChanged.current) void getCurrentWindow().setFullscreen(false).catch(() => {});
  }, []);
  const close = () => {
    if (rendering) return;
    ++request.current;
    if (nativeChanged.current) void getCurrentWindow().setFullscreen(false).catch(() => {});
    nativeChanged.current = false;
    onClose();
  };
  const makePlayback = async () => {
    setRendering(true); setError("");
    try {
      setPlayback(await invoke<string>("comparison_playback", { ffmpeg, source, outputFile: output,
        sourceTime: Math.max(0, start + (frame + offset) / fps), outputTime: frame / fps }));
    } catch (e) { setError(String(e)); } finally { setRendering(false); }
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (playback || rendering) return;
      if ((e.target as HTMLElement)?.closest("input,textarea,select,[contenteditable=true],[role=combobox]")) return;
      if (e.key === "Escape" && full) { e.preventDefault(); e.stopPropagation(); void setFullscreen(false); return; }
      if (e.key.toLowerCase() === "f") { e.preventDefault(); void setFullscreen(!full); return; }
      if (!info) return;
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault(); const delta = (e.shiftKey ? 10 : 1) * (e.key === "ArrowLeft" ? -1 : 1);
        setFrame(f => Math.max(0, Math.min(last, f + delta)));
      } else if (e.key === "Home" || e.key === "End") {
        e.preventDefault(); setFrame(e.key === "Home" ? 0 : last);
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [full, info, last, setFullscreen, playback, rendering]);
  const pane = (v: View) => <Pane images={images} view={v} wipe={wipe} zoom={zoom} pan={pan} setPan={setPan} />;
  return <Dialog open onClose={(_, reason) => { if (reason === "escapeKeyDown" && full) void setFullscreen(false); else close(); }}
    fullScreen={full} maxWidth={false}
    slotProps={{ paper: { sx: full ? { display: "flex", flexDirection: "column" } :
      { width: "94vw", height: "88vh", maxHeight: "94vh", maxWidth: "none", m: 1 } } }}>
    <DialogTitle sx={{ py: 1.5 }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Box><Typography variant="h6" fontWeight={750}>Frame comparison</Typography>
          <Typography variant="caption" color="text.secondary">{info ? `${info.width} × ${info.height} output · ${info.fps.toFixed(3)} fps` : "Reading video metadata"}</Typography></Box>
        <Tooltip title={full ? "Exit fullscreen (F)" : "Fullscreen (F)"}><IconButton aria-label="Toggle fullscreen" onClick={() => void setFullscreen(!full)}>
          {full ? <FullscreenExitIcon /> : <FullscreenIcon />}</IconButton></Tooltip>
      </Stack>
    </DialogTitle>
    <DialogContent sx={{ display: "flex", flexDirection: "column", minHeight: 0, gap: 1.5, overflow: "auto" }}>
      <Stack direction="row" gap={1} flexWrap="wrap" alignItems="center">
        <TextField select label="View" value={view} onChange={e => setView(e.target.value as View)} sx={{ width: 150 }}>
          <MenuItem value="side">Side by side</MenuItem><MenuItem value="wipe">Wipe</MenuItem>
          <MenuItem value="source">Source only</MenuItem><MenuItem value="output">Output only</MenuItem>
        </TextField>
        <TextField select label="Zoom" value={zoom} onChange={e => { setZoom(Number(e.target.value)); setPan(zero); }} sx={{ width: 115 }}>
          {[1, 1.25, 1.5, 2, 4].map(z => <MenuItem key={z} value={z}>{z === 1 ? "Fit" : `${z*100}%`}</MenuItem>)}
        </TextField>
        <Tooltip title="Reset zoom and pan"><IconButton onClick={() => { setZoom(1); setPan(zero); }}><RestartAltIcon /></IconButton></Tooltip>
        <Button variant="outlined" disabled={!info || rendering} onClick={() => void makePlayback()}>Play synchronized clip</Button>
        {rendering && <Button onClick={() => void invoke("cancel_benchmark")}>Cancel rendering</Button>}
        <TextField select label="Detail" value={width} onChange={e => setWidth(Number(e.target.value))} sx={{ width: 145 }}>
          <MenuItem value={1920}>Up to 1920 px</MenuItem><MenuItem value={3840}>Up to 3840 px</MenuItem><MenuItem value={0}>Original pixels</MenuItem>
        </TextField>
        {loading && <CircularProgress size={20} />}
      </Stack>
      {error && <Alert severity="warning">{error}</Alert>}
      <Box sx={{ flex: 1, minHeight: 180, display: "flex", flexDirection: "column" }}>
        <Stack direction="row" spacing={1} sx={{ flex: 1, minHeight: 0 }}>
          {view === "side" ? <>
            <Stack sx={{ flex: 1, minWidth: 0, minHeight: 0 }}><Typography variant="caption" color="text.secondary">Source</Typography>{pane("source")}</Stack>
            <Stack sx={{ flex: 1, minWidth: 0, minHeight: 0 }}><Typography variant="caption" color="text.secondary">Output</Typography>{pane("output")}</Stack>
          </> : <Stack sx={{ flex: 1, minWidth: 0, minHeight: 0 }}>
            <Typography variant="caption" color="text.secondary">{view === "wipe" ? "Source left · Output right" : view === "source" ? "Source" : "Output"}</Typography>
            {pane(view)}
          </Stack>}
        </Stack>
      </Box>
      {view === "wipe" && <Stack direction="row" spacing={2} alignItems="center"><Typography variant="caption">Wipe</Typography>
        <Slider aria-label="Wipe position" value={wipe} onChange={(_, v) => setWipe(v as number)} /></Stack>}
      <Slider aria-label="Frame timeline" min={0} max={Math.max(1,last)} step={1} disabled={!info || last < 1}
        value={frame} onChange={(_, v) => setFrame(Math.min(last,v as number))} />
      <Stack direction="row" gap={0.5} alignItems="center" flexWrap="wrap">
        <Tooltip title="First frame (Home)"><span><IconButton disabled={!info} onClick={() => setFrame(0)}><FirstPageIcon /></IconButton></span></Tooltip>
        <Tooltip title="Previous frame (Left)"><span><IconButton disabled={!info || frame === 0} onClick={() => setFrame(f => Math.max(0,f-1))}><ChevronLeftIcon /></IconButton></span></Tooltip>
        <Tooltip title="Next frame (Right)"><span><IconButton disabled={!info || frame >= last} onClick={() => setFrame(f => Math.min(last,f+1))}><ChevronRightIcon /></IconButton></span></Tooltip>
        <Tooltip title="Last frame (End)"><span><IconButton disabled={!info} onClick={() => setFrame(last)}><LastPageIcon /></IconButton></span></Tooltip>
        <TextField label="Frame" type="number" value={frame} onChange={e => setFrame(Math.max(0,Math.min(last,Math.trunc(Number(e.target.value)) || 0)))} sx={{ width: 105 }} />
        <Typography variant="body2">/ {last} · {clock(frame / fps)}</Typography>
      </Stack>
      <Stack direction="row" gap={1} flexWrap="wrap" alignItems="center">
        <TextField label="Frame rate" type="number" value={fps} onChange={e => {
          const n = Number(e.target.value); if (n > 0 && n <= 240) setFps(n);
        }} sx={{ width: 125 }} slotProps={{ htmlInput: { step: 0.001 } }} />
        <TextField label="Source sync offset (frames)" type="number" value={offset}
          onChange={e => setOffset(Math.max(-120,Math.min(120,Math.trunc(Number(e.target.value)) || 0)))} sx={{ width: 215 }} />
        <Typography variant="caption" color="text.secondary">Arrow keys step one frame. Shift + arrow steps ten. Drag to pan when zoomed.</Typography>
      </Stack>
      <Typography variant="caption" color="text.secondary">
        Source starts at {clock(start)}. Adjust sync for approximate preview seeks. Variable-frame-rate clips may need manual alignment.
      </Typography>
    </DialogContent>
    <DialogActions><Button disabled={rendering} onClick={close}>Close comparison</Button></DialogActions>
    <Dialog open={!!playback} maxWidth="lg" fullWidth onClose={() => setPlayback("")}>
      <DialogTitle>Synchronized playback</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Typography variant="body2">Source on the left, output on the right. Both views share one playback clock. This local 10-second proxy uses reduced resolution.</Typography>
          <TextField select label="Playback zoom" value={playZoom} onChange={e => setPlayZoom(Number(e.target.value))}>
            {[1,1.5,2,3].map(z => <MenuItem key={z} value={z}>{z*100}%</MenuItem>)}
          </TextField>
          <Box sx={{ overflow: "auto", maxHeight: "65vh", bgcolor: "#080b0f" }}>
            <Box component="video" key={playback} src={playback} controls autoPlay playsInline
              sx={{ display: "block", width: `${playZoom*100}%`, maxWidth: "none" }} />
          </Box>
        </Stack>
      </DialogContent>
      <DialogActions><Button onClick={() => setPlayback("")}>Close playback</Button></DialogActions>
    </Dialog>
  </Dialog>;
}
