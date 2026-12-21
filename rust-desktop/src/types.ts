export type Options = {
  width: number; height: number; algorithm: string; quality: number; strength: number;
  codec: string; cq: number; maxrate: number; audio: string; preserve: boolean;
  preview: boolean; start: number; length: number;
  aspect: string; preset: string; rateMode: string; bitrate: number; multipass: string;
  aq: boolean; temporalAq: boolean; lookahead: number; gop: number; depth: number;
  audioBitrate: number; subtitles: boolean; chapters: boolean;
  deinterlace: string; denoise: number; deband: number;
  scenes: { start: number; end: number; quality: number }[];
  sceneSource?: string;
};
