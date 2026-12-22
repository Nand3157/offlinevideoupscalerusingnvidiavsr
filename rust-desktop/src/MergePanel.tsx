import React, { useEffect, useState } from "react";
import { Alert, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, Divider,
  IconButton, LinearProgress, MenuItem, Stack, TextField, Tooltip, Typography } from "@mui/material";
import ArrowUpwardIcon from "@mui/icons-material/ArrowUpward";
import ArrowDownwardIcon from "@mui/icons-material/ArrowDownward";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";

type Job = { id: string; source: string; status: string; result?: { path: string; start: number } };
type Props = { jobs: Job[]; ffmpeg: string; ffprobe: string; busy: boolean;
  onMove: (id: string, delta: number) => void; onClose: () => void };
const name = (p: string) => p.split(/[\\/]/).pop() || p;

export default function MergePanel({ jobs, ffmpeg, ffprobe, busy, onMove, onClose }: Props) {
  const [included, setIncluded] = useState<string[]>(() => jobs.filter(j => j.status === "Done" && j.result).map(j => j.id));
  const [mode, setMode] = useState("copy");
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState("");
  const [result, setResult] = useState("");
  const selected = jobs.filter(j => included.includes(j.id) && j.status === "Done" && j.result);
  useEffect(() => {
    const listener = listen<{ percent: number }>("merge-progress", e => setProgress(e.payload.percent));
    return () => { void listener.then(unlisten => unlisten()); };
  }, []);
  const merge = async () => {
    setError(""); setResult("");
    const first = selected[0]?.result?.path;
    if (!first) return;
    const target = await save({ defaultPath: first.replace(/\.[^.\\/]+$/, "_combined.mkv"),
      filters: [{ name: "Matroska", extensions: ["mkv"] }, { name: "MP4", extensions: ["mp4"] }] });
    if (!target) return;
    setRunning(true); setProgress(0);
    try {
      const path = await invoke<string>("merge_exports", { ffmpeg, ffprobe, mode, target,
        files: selected.map(j => j.result!.path) });
      setResult(path);
    } catch (e) { setError(String(e)); } finally { setRunning(false); }
  };
  return <Dialog open fullWidth maxWidth="md" onClose={() => { if (!running) onClose(); }}>
    <DialogTitle>Combine exports</DialogTitle>
    <DialogContent>
      <Stack spacing={2}>
        <Typography variant="body2" color="text.secondary">Arrange the queue in playback order and select completed full exports to combine. Reordering also changes the main queue.</Typography>
        <Stack sx={{ maxHeight: 340, overflow: "auto" }} divider={<Divider />}>
          {jobs.length === 0 && <Typography color="text.secondary">Add videos to the queue first.</Typography>}
          {jobs.map((j,i) => <Stack key={j.id} direction="row" alignItems="center" spacing={1} sx={{ py: 1 }}>
            <Checkbox checked={included.includes(j.id) && j.status === "Done"} disabled={running || busy || j.status !== "Done" || !j.result}
              onChange={e => setIncluded(a => e.target.checked ? [...a,j.id] : a.filter(id => id !== j.id))} />
            <Typography variant="caption">{i+1}</Typography>
            <Typography noWrap title={j.result?.path || j.source} sx={{ flex: 1 }}>{name(j.result?.path || j.source)} · {j.status}</Typography>
            <Tooltip title="Move up"><span><IconButton disabled={running || busy || i === 0} onClick={() => onMove(j.id,-1)}><ArrowUpwardIcon /></IconButton></span></Tooltip>
            <Tooltip title="Move down"><span><IconButton disabled={running || busy || i === jobs.length-1} onClick={() => onMove(j.id,1)}><ArrowDownwardIcon /></IconButton></span></Tooltip>
          </Stack>)}
        </Stack>
        <TextField select label="Merge method" value={mode} disabled={running} onChange={e => setMode(e.target.value)}>
          <MenuItem value="copy">Stream copy · fastest, preserves quality</MenuItem>
          <MenuItem value="normalize">Normalize SDR · re-encode mixed exports</MenuItem>
        </TextField>
        <Typography variant="caption" color="text.secondary">{mode === "copy"
          ? "Requires matching streams, including codec, dimensions, frame rate and audio layout."
          : "Uses the first export’s dimensions and frame rate. Pads other sizes, uses the first audio track or silence, and encodes 8-bit H.264/AAC. HDR and Dolby Vision are unsupported."}</Typography>
        {(!ffmpeg || !ffprobe) && <Alert severity="warning">Configure FFmpeg and ffprobe in Tool settings first.</Alert>}
        {error && <Alert severity="warning">{error}</Alert>}
        {result && <Alert severity="success" sx={{ overflowWrap: "anywhere" }}>Combined file saved to {result}</Alert>}
        {running && <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={progress} />}
      </Stack>
    </DialogContent>
    <DialogActions>
      {running ? <Button color="error" onClick={() => void invoke("cancel_merge")}>Cancel merge</Button> : <>
        <Button onClick={onClose}>Close</Button>
        <Button variant="contained" disabled={busy || !ffmpeg || !ffprobe || selected.length < 2 || selected.length > 50}
          onClick={() => void merge()}>Save combined video</Button>
      </>}
    </DialogActions>
  </Dialog>;
}
